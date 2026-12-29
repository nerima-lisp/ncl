//! Allocation failures, malformed records, and failing callbacks at the condition-system
//! entry points.

use ncl_conditions::{
    ConditionClass, ConditionError, compute_restarts, condition_class, find_restart,
    make_condition, pop_cleanup, push_cleanup, push_handler, push_restart, signal, signal_matched,
};
use ncl_object::{
    BuiltinArgs, ConditionHandlerInvoker, FunctionObject, HeapRootedWord, Instance, MultipleValues,
    ObjectError, Package, Runtime, StorageCondition, ThreadContext, Word, instance_class,
    make_cons, make_instance, make_simple_vector, make_string, set_symbol_value, simple_vector_set,
    slot_set, symbol_value,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; registration is the longest at a few allocations per symbol.
const ALLOCATION_LIMIT: usize = 8192;
/// Slots of a restart, in the order `push_restart` writes them.
const NAME: usize = 0;
const INTERACTIVE: usize = 3;
const CONDITIONS: usize = 7;

#[derive(Clone, Copy, Debug)]
enum Argument<'a> {
    Symbol(&'a str),
    Keyword(&'a str),
    Text(&'a str),
    Fixnum(i64),
    /// A fresh `SIMPLE-ERROR`.
    Condition,
    /// The active restart.
    Restart,
    /// A list of the active restart.
    Restarts,
    Nil,
    List(&'a [Self]),
    Cons(&'a Self, &'a Self),
}

use Argument::{Condition, Cons, Fixnum, Keyword, List, Nil, Restart, Restarts, Symbol, Text};

const CL: &str = "COMMON-LISP";
const EXT: &str = "NCL-EXT";

type Call<'a> = (&'a str, &'a str, &'a [Argument<'a>]);

fn unregistered() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

/// A runtime with one active restart named `R`, whose functions are builtins.
fn with_restart() -> Result<(Runtime, ThreadContext), ConditionError> {
    let (runtime, mut ctx) = unregistered()?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    let function = builtin(&runtime, &mut ctx, CL, "CONTINUE")?.as_word();
    let name = make_string(&mut ctx, &runtime, &['R'])?;
    push_restart(
        &mut ctx,
        &runtime,
        name,
        function,
        Word::NIL,
        function,
        Word::NIL,
    )?;
    Ok((runtime, ctx))
}

#[test]
fn restart_lookup_rejects_different_and_invalid_names() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let other = make_string(&mut ctx, &runtime, &['Q'])?;
    assert_eq!(find_restart(&ctx, other), Ok(None));
    assert_eq!(
        find_restart(&ctx, Word::fixnum(5)),
        Err(ConditionError::Object(ObjectError::TypeError))
    );
    Ok(())
}

fn set_restart_slot(
    ctx: &mut ThreadContext,
    restart: Word,
    slot: usize,
    value: Word,
) -> Result<(), ObjectError> {
    slot_set(ctx, Instance::from_word(restart), slot, value)
}

fn builtin(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<FunctionObject, ObjectError> {
    let word = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    FunctionObject::try_from(word)
}

fn intern(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, package)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn argument(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    argument: Argument<'_>,
) -> Result<HeapRootedWord, ConditionError> {
    let word = match argument {
        Symbol(name) => intern(runtime, ctx, CL, name)?,
        Keyword(name) => intern(runtime, ctx, "KEYWORD", name)?,
        Text(value) => make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())?,
        Fixnum(value) => Word::fixnum(value),
        Condition => {
            let class = condition_class(ctx, runtime, "SIMPLE-ERROR").ok_or(ObjectError::Layout)?;
            make_condition(ctx, runtime, class, &[])?
        }
        Restart => ctx.condition_handler_head(),
        Restarts => {
            let restart = ctx.condition_handler_head();
            make_cons(ctx, runtime, restart, Word::NIL)?
        }
        Nil => Word::NIL,
        List(items) => {
            let list = HeapRootedWord::new(ctx, Word::NIL)?;
            for &item in items.iter().rev() {
                let item = self::argument(runtime, ctx, item)?;
                list.set(make_cons(ctx, runtime, item.get(), list.get())?);
            }
            list.get()
        }
        Cons(head, tail) => {
            let head = self::argument(runtime, ctx, *head)?;
            let tail = self::argument(runtime, ctx, *tail)?;
            make_cons(ctx, runtime, head.get(), tail.get())?
        }
    };
    Ok(HeapRootedWord::new(ctx, word)?)
}

fn root_arguments(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    arguments: &[Argument<'_>],
) -> Result<Vec<HeapRootedWord>, ConditionError> {
    arguments
        .iter()
        .map(|&value| argument(runtime, ctx, value))
        .collect()
}

fn call_rooted(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
    arguments: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let callee = builtin(runtime, ctx, package, name)?;
    let words = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    runtime.call_builtin(ctx, callee, &words)
}

/// The outcome of one call. The outer error is a failure to set the call up.
fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (package, name, arguments): Call<'_>,
) -> Result<Result<Word, ObjectError>, ConditionError> {
    let words = root_arguments(runtime, ctx, arguments)?;
    Ok(call_rooted(runtime, ctx, package, name, &words))
}

fn fail_allocation_after(ctx: &mut ThreadContext, count: usize) -> Result<(), ObjectError> {
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    Ok(())
}

/// Fail each allocation of a call in turn. Return how many there were and the outcome of the
/// call that none of them stopped.
///
/// Every step takes a fresh runtime. A call interns symbols, so reusing one runtime would
/// shift the later allocations and skip some of them.
fn sweep(
    (package, name, arguments): Call<'_>,
    prepare: fn(&Runtime, &mut ThreadContext) -> Result<(), ConditionError>,
) -> Result<(usize, Result<Word, ObjectError>), ConditionError> {
    for count in 0..ALLOCATION_LIMIT {
        let outcome = outcome_failing_after(count, (package, name, arguments), prepare)?;
        if outcome != Err(EXHAUSTED) {
            return Ok((count, outcome));
        }
    }
    Err(ConditionError::from(ObjectError::Layout))
}

/// The outcome of one call on a fresh runtime whose allocation number `count` fails.
fn outcome_failing_after(
    count: usize,
    (package, name, arguments): Call<'_>,
    prepare: fn(&Runtime, &mut ThreadContext) -> Result<(), ConditionError>,
) -> Result<Result<Word, ObjectError>, ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let words = root_arguments(&runtime, &mut ctx, arguments)?;
    prepare(&runtime, &mut ctx)?;
    fail_allocation_after(&mut ctx, count)?;
    let outcome = call_rooted(&runtime, &mut ctx, package, name, &words);
    fail_allocation_after(&mut ctx, usize::MAX)?;
    Ok(outcome)
}

/// Fail each allocation of a call in turn until it succeeds, and return how many failed it.
///
/// Unlike `sweep` this accepts any error on the way: a lookup that answers `Option` reports
/// an exhausted heap as a missing class or a rejected specifier.
fn sweep_until_success(
    case: Call<'_>,
    prepare: fn(&Runtime, &mut ThreadContext) -> Result<(), ConditionError>,
) -> Result<usize, ConditionError> {
    for count in 0..ALLOCATION_LIMIT {
        if outcome_failing_after(count, case, prepare)?.is_ok() {
            return Ok(count);
        }
    }
    Err(ConditionError::from(ObjectError::Layout))
}

fn forget_common_lisp(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ConditionError> {
    // `CL` still names the old package, so leaving it would make a new one a conflict.
    for name in [CL, "CL"] {
        let name = argument(runtime, ctx, Text(name))?;
        assert!(runtime.unregister_package_name(ctx, name.get())?);
    }
    Ok(())
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the invoker type returns a result"
)]
const fn return_a_fixnum(
    _ctx: &mut ThreadContext,
    _function: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(3))
}

const fn fail(
    _ctx: &mut ThreadContext,
    _function: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

/// Answer every call into Lisp with a fixnum.
fn with_fixnum_evaluator(ctx: &mut ThreadContext) {
    let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));
    ctx.set_condition_handler_invoker(return_a_fixnum);
}

#[test]
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = unregistered()?;
        fail_allocation_after(&mut ctx, count)?;
        let outcome = ncl_conditions::register(&runtime, &mut ctx);
        fail_allocation_after(&mut ctx, usize::MAX)?;
        if outcome.is_ok() {
            assert!(count > 0);
            return Ok(());
        }
        assert_eq!(outcome, Err(EXHAUSTED), "allocation {count}");
    }
    Err(ObjectError::Layout)
}

#[test]
fn returning_operators_report_each_failed_allocation() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 6] = [
        (
            CL,
            "MAKE-CONDITION",
            &[Symbol("SIMPLE-ERROR"), Keyword("FORMAT-CONTROL"), Text("x")],
        ),
        (CL, "SIGNAL", &[Text("x"), Fixnum(1)]),
        (CL, "SIGNAL", &[Symbol("SIMPLE-CONDITION")]),
        (CL, "WARN", &[Text("x"), Fixnum(1)]),
        (
            EXT,
            "PUSH-RESTART",
            &[Text("S"), Fixnum(0), Fixnum(0), Fixnum(0), Fixnum(0)],
        ),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Restarts]),
    ];
    for case in calls {
        let (allocations, outcome) = sweep(case, |_, _| Ok(()))?;
        assert!(allocations > 0, "{case:?}");
        assert!(outcome.is_ok(), "{case:?}: {outcome:?}");
    }
    // Looking a restart up by its symbol allocates nothing, so there is no
    // allocation to fail.
    let allocation_free: [Call<'_>; 4] = [
        (CL, "INVOKE-RESTART", &[Symbol("R"), Fixnum(1)]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Symbol("R")]),
        (CL, "FIND-RESTART", &[Symbol("R"), Condition]),
        (CL, "USE-VALUE", &[Fixnum(1)]),
    ];
    for case in allocation_free {
        let (allocations, outcome) = sweep(case, |_, _| Ok(()))?;
        assert_eq!(allocations, 0, "{case:?}");
        assert!(outcome.is_ok(), "{case:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn unhandled_conditions_report_each_failed_allocation() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 5] = [
        (CL, "ERROR", &[Text("x"), Fixnum(1)]),
        (
            CL,
            "INVALID-METHOD-ERROR",
            &[Fixnum(0), Text("x"), Fixnum(1)],
        ),
        (CL, "CERROR", &[Text("go on"), Text("x"), Fixnum(1)]),
        (CL, "BREAK", &[]),
        (CL, "BREAK", &[Text("x"), Fixnum(1)]),
    ];
    for case in calls {
        let (allocations, outcome) = sweep(case, |_, _| Ok(()))?;
        assert!(allocations > 0, "{case:?}");
        assert_eq!(outcome, Err(ObjectError::Unsupported), "{case:?}");
    }
    Ok(())
}

#[test]
fn a_missing_package_is_made_again_or_reported() -> Result<(), ConditionError> {
    let (allocations, outcome) = sweep((CL, "RESTART-NAME", &[Restart]), forget_common_lisp)?;
    assert!(allocations > 0);
    assert!(outcome.is_ok(), "{outcome:?}");
    let (allocations, outcome) = sweep((CL, "INVOKE-DEBUGGER", &[Condition]), forget_common_lisp)?;
    assert!(allocations > 0);
    assert!(outcome.is_err());
    Ok(())
}

#[test]
fn a_malformed_designator_is_an_error() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 30] = [
        (CL, "MAKE-CONDITION", &[Fixnum(1)]),
        (CL, "MAKE-CONDITION", &[Symbol("CAR")]),
        (CL, "SIGNAL", &[Fixnum(1)]),
        (CL, "SIGNAL", &[Symbol("CAR")]),
        (CL, "WARN", &[Fixnum(1)]),
        (CL, "ERROR", &[Fixnum(1)]),
        (CL, "INVALID-METHOD-ERROR", &[Fixnum(0), Fixnum(1)]),
        (CL, "CERROR", &[Text("go on"), Fixnum(1)]),
        (CL, "BREAK", &[Fixnum(1)]),
        (CL, "SIGNAL", &[Restart]),
        (CL, "ERROR", &[Restart]),
        (CL, "WARN", &[Restart]),
        (CL, "WARN", &[Restart, Fixnum(1)]),
        (CL, "INVOKE-RESTART", &[Fixnum(1)]),
        (CL, "INVOKE-RESTART", &[Symbol("ABSENT")]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Fixnum(1)]),
        (CL, "INVOKE-RESTART", &[Condition]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Condition]),
        (CL, "RESTART-NAME", &[Condition]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Symbol("ABSENT")]),
        (CL, "RESTART-NAME", &[Fixnum(1)]),
        (CL, "TYPE-ERROR-DATUM", &[Fixnum(1)]),
        (CL, "CELL-ERROR-NAME", &[Fixnum(1)]),
        (EXT, "COERCE-CONDITION", &[Fixnum(1), Text("x")]),
        (EXT, "COERCE-CONDITION", &[Symbol("CAR"), Text("x")]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Fixnum(1)]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Condition]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, List(&[Condition])]),
        (EXT, "DISSOCIATE-RESTARTS", &[Fixnum(1)]),
        (EXT, "DISSOCIATE-RESTARTS", &[List(&[Condition])]),
    ];
    for case in calls {
        let (runtime, mut ctx) = with_restart()?;
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_list_of_restarts_holds_only_restarts() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let condition = argument(&runtime, &mut ctx, Condition)?;
    let restart = ctx.condition_handler_head();
    let numbers = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    let numbers = HeapRootedWord::new(&ctx, numbers)?;
    let dotted = make_cons(&mut ctx, &runtime, restart, Word::fixnum(1))?;
    let dotted = HeapRootedWord::new(&ctx, dotted)?;
    for restarts in [numbers.get(), dotted.get()] {
        let associate = builtin(&runtime, &mut ctx, EXT, "ASSOCIATE-RESTARTS")?;
        assert!(
            runtime
                .call_builtin(&mut ctx, associate, &[condition.get(), restarts])
                .is_err()
        );
        let dissociate = builtin(&runtime, &mut ctx, EXT, "DISSOCIATE-RESTARTS")?;
        assert!(
            runtime
                .call_builtin(&mut ctx, dissociate, &[restarts])
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn absent_restarts_are_nil_or_a_control_error() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 4] = [
        (CL, "FIND-RESTART", &[Symbol("ABSENT")]),
        (CL, "USE-VALUE", &[Fixnum(1)]),
        (CL, "STORE-VALUE", &[Fixnum(1)]),
        (CL, "CONTINUE", &[]),
    ];
    let (runtime, mut ctx) = with_restart()?;
    for case in calls {
        assert_eq!(call(&runtime, &mut ctx, case)?, Ok(Word::NIL), "{case:?}");
    }
    // CLHS requires these two to signal when there is no such restart.
    for name in ["ABORT", "MUFFLE-WARNING"] {
        let outcome = call(&runtime, &mut ctx, (CL, name, &[]))?;
        assert_eq!(outcome, Err(ObjectError::ControlError), "{name}");
    }
    Ok(())
}

#[test]
fn find_restart_callback_rejects_missing_arguments_and_unregistered_context()
-> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let function = builtin(&runtime, &mut ctx, CL, "FIND-RESTART")?;
    let implementation = runtime
        .builtin_implementation(&ctx, function)
        .ok_or(ObjectError::UndefinedFunction)?;
    let empty = BuiltinArgs::new(&[]);
    assert_eq!(
        (implementation.function)(&mut ctx, &runtime, &empty, &mut MultipleValues::new()),
        Err(ObjectError::TypeError)
    );
    let words = [Word::fixnum(1)];
    let args = BuiltinArgs::new(&words);
    let mut unregistered = ThreadContext::new();
    assert_eq!(
        (implementation.function)(
            &mut unregistered,
            &runtime,
            &args,
            &mut MultipleValues::new(),
        ),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn restart_objects_designate_themselves() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let restart = ctx.condition_handler_head();
    assert_eq!(
        call(&runtime, &mut ctx, (CL, "FIND-RESTART", &[Restart]))?,
        Ok(restart)
    );
    for name in ["INVOKE-RESTART", "INVOKE-RESTART-INTERACTIVELY"] {
        assert_eq!(
            call(&runtime, &mut ctx, (CL, name, &[Restart]))?,
            Ok(Word::NIL),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn restart_object_is_hidden_from_other_conditions() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let own = argument(&runtime, &mut ctx, Condition)?;
    let restarts = argument(&runtime, &mut ctx, Restarts)?;
    let associate = builtin(&runtime, &mut ctx, EXT, "ASSOCIATE-RESTARTS")?;
    runtime.call_builtin(&mut ctx, associate, &[own.get(), restarts.get()])?;
    let restart = ctx.condition_handler_head();
    let find = builtin(&runtime, &mut ctx, CL, "FIND-RESTART")?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, find, &[restart, own.get()]),
        Ok(restart)
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            (CL, "FIND-RESTART", &[Restart, Condition])
        )?,
        Ok(Word::NIL)
    );
    Ok(())
}

#[test]
fn an_association_hides_a_restart_from_other_conditions() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let restart = ctx.condition_handler_head();
    let own = argument(&runtime, &mut ctx, Condition)?;
    let restarts = argument(&runtime, &mut ctx, Restarts)?;
    let name = argument(&runtime, &mut ctx, Symbol("R"))?;
    let associate = builtin(&runtime, &mut ctx, EXT, "ASSOCIATE-RESTARTS")?;
    runtime.call_builtin(&mut ctx, associate, &[own.get(), restarts.get()])?;

    let find = builtin(&runtime, &mut ctx, CL, "FIND-RESTART")?;
    assert_eq!(
        runtime.call_builtin(&mut ctx, find, &[name.get(), own.get()]),
        Ok(restart)
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            (CL, "FIND-RESTART", &[Symbol("R"), Condition])
        )?,
        Ok(Word::NIL)
    );
    assert_eq!(
        call(&runtime, &mut ctx, (CL, "COMPUTE-RESTARTS", &[Condition]))?,
        Ok(Word::NIL)
    );
    Ok(())
}

#[test]
fn a_malformed_association_is_an_error() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let restart = ctx.condition_handler_head();
    set_restart_slot(&mut ctx, restart, CONDITIONS, Word::fixnum(1))?;
    let calls: [Call<'_>; 4] = [
        (CL, "FIND-RESTART", &[Symbol("R"), Condition]),
        (CL, "FIND-RESTART", &[Restart, Condition]),
        (CL, "COMPUTE-RESTARTS", &[Condition]),
        (EXT, "DISSOCIATE-RESTARTS", &[Restarts]),
    ];
    for case in calls {
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_malformed_chain_is_an_error() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 10] = [
        (CL, "SIGNAL", &[Text("x")]),
        (CL, "WARN", &[Text("x")]),
        (CL, "ERROR", &[Text("x")]),
        (CL, "CERROR", &[Text("go on"), Text("x")]),
        (CL, "FIND-RESTART", &[Symbol("R")]),
        (CL, "COMPUTE-RESTARTS", &[]),
        (CL, "INVOKE-RESTART", &[Symbol("R")]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Symbol("R")]),
        (CL, "USE-VALUE", &[Fixnum(1)]),
        (
            EXT,
            "PUSH-RESTART",
            &[Text("S"), Fixnum(0), Fixnum(0), Fixnum(0), Fixnum(0)],
        ),
    ];
    for case in calls {
        let (runtime, mut ctx) = with_restart()?;
        ctx.set_condition_handler_head(Word::fixnum(1));
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
        assert_ne!(outcome, Err(ObjectError::Unsupported), "{case:?}");
    }
    Ok(())
}

#[test]
fn a_truncated_record_is_an_error() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let name = argument(&runtime, &mut ctx, Text("R"))?;
    let other = argument(&runtime, &mut ctx, Text("OTHER"))?;
    // Tag 0 marks a handler record, the only record that is a vector.
    let records = [
        (false, vec![]),
        (false, vec![Word::fixnum(0)]),
        (false, vec![Word::fixnum(1), name.get()]),
        (true, vec![]),
        (true, vec![name.get()]),
        (true, vec![other.get()]),
    ];
    for (is_restart, slots) in records {
        let record = if is_restart {
            make_instance(&mut ctx, &runtime, Word::fixnum(1), &slots)?.into()
        } else {
            make_simple_vector(&mut ctx, &runtime, &slots)?
        };
        ctx.set_condition_handler_head(record);
        assert!(find_restart(&ctx, name.get()).is_err(), "{slots:?}");
        assert!(compute_restarts(&mut ctx, &runtime).is_err(), "{slots:?}");
        let pushed = push_restart(
            &mut ctx,
            &runtime,
            name.get(),
            Word::NIL,
            Word::NIL,
            Word::NIL,
            Word::NIL,
        );
        assert!(pushed.is_err(), "{slots:?}");
    }
    Ok(())
}

#[test]
fn restart_names_are_strings_or_nil() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let restart = ctx.condition_handler_head();
    set_restart_slot(&mut ctx, restart, NAME, Word::NIL)?;
    assert_eq!(
        call(&runtime, &mut ctx, (CL, "RESTART-NAME", &[Restart]))?,
        Ok(Word::NIL)
    );
    set_restart_slot(&mut ctx, restart, NAME, Word::fixnum(1))?;
    assert!(call(&runtime, &mut ctx, (CL, "RESTART-NAME", &[Restart]))?.is_err());
    assert!(call(&runtime, &mut ctx, (CL, "FIND-RESTART", &[Symbol("R")]))?.is_err());
    Ok(())
}

#[test]
fn an_interactive_function_must_be_callable_and_return_a_list() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));
    let interactively: Call<'_> = (CL, "INVOKE-RESTART-INTERACTIVELY", &[Restart]);
    ctx.set_condition_handler_invoker(return_a_fixnum);
    assert_eq!(
        call(&runtime, &mut ctx, interactively)?,
        Err(ObjectError::TypeError)
    );
    ctx.set_condition_handler_invoker(fail);
    assert_eq!(
        call(&runtime, &mut ctx, interactively)?,
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call(&runtime, &mut ctx, (CL, "INVOKE-RESTART", &[Symbol("R")]))?,
        Err(ObjectError::TypeError)
    );

    let undefined = argument(&runtime, &mut ctx, Symbol("NAMES-NO-FUNCTION"))?;
    let restart = ctx.condition_handler_head();
    for designator in [undefined.get(), Word::fixnum(1)] {
        set_restart_slot(&mut ctx, restart, INTERACTIVE, designator)?;
        assert_eq!(
            call(&runtime, &mut ctx, interactively)?,
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn a_failing_handler_stops_the_signal() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 4] = [
        (CL, "SIGNAL", &[Text("x")]),
        (CL, "WARN", &[Text("x")]),
        (CL, "ERROR", &[Text("x")]),
        (CL, "CERROR", &[Text("go on"), Text("x")]),
    ];
    for case in calls {
        let (runtime, mut ctx) = with_restart()?;
        let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));
        ctx.set_condition_handler_invoker(fail);
        let class = condition_class(&mut ctx, &runtime, "CONDITION").ok_or(ObjectError::Layout)?;
        push_handler(&mut ctx, &runtime, class, Word::NIL)?;
        assert_eq!(
            call(&runtime, &mut ctx, case)?,
            Err(ObjectError::TypeError),
            "{case:?}"
        );
    }
    Ok(())
}

#[test]
fn the_debugger_hook_is_restored_after_it_returns_or_fails() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let hook = builtin(&runtime, &mut ctx, CL, "ABORT")?.as_word();
    let variable = argument(&runtime, &mut ctx, Symbol("*DEBUGGER-HOOK*"))?;
    set_symbol_value(&mut ctx, variable.get(), hook)?;
    let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));

    let debugger: Call<'_> = (CL, "INVOKE-DEBUGGER", &[Condition]);
    ctx.set_condition_handler_invoker(return_a_fixnum);
    assert_eq!(
        call(&runtime, &mut ctx, debugger)?,
        Err(ObjectError::Unsupported)
    );
    assert_eq!(symbol_value(&ctx, variable.get()), Ok(hook));
    ctx.set_condition_handler_invoker(fail);
    assert_eq!(
        call(&runtime, &mut ctx, debugger)?,
        Err(ObjectError::TypeError)
    );
    assert_eq!(symbol_value(&ctx, variable.get()), Ok(hook));
    Ok(())
}

#[test]
fn cleanup_records_chain_and_report_failures() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    push_cleanup(&mut ctx, &runtime, Word::NIL)?;
    let outer = ctx.control_pointers();
    let inner = push_cleanup(&mut ctx, &runtime, Word::NIL)?;
    assert_ne!(ctx.control_pointers(), outer);
    pop_cleanup(&mut ctx, inner);
    assert_eq!(ctx.control_pointers(), outer);

    fail_allocation_after(&mut ctx, 0)?;
    let exhausted = push_cleanup(&mut ctx, &runtime, Word::NIL);
    fail_allocation_after(&mut ctx, usize::MAX)?;
    assert_eq!(exhausted, Err(ConditionError::from(EXHAUSTED)));
    assert_eq!(ctx.control_pointers(), outer);

    let malformed = usize::try_from(Word::fixnum(1).bits()).map_err(|_| ObjectError::Layout)?;
    ctx.set_control_pointers(outer.0, Some(malformed), outer.2);
    assert!(push_cleanup(&mut ctx, &runtime, Word::NIL).is_err());
    Ok(())
}

/// `DEFINE-CONDITION-CLASS` of `PROBE`, a subclass of `ERROR` with `slots` and `defaults`.
fn define_probe(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    slots: Argument<'_>,
    defaults: Argument<'_>,
) -> Result<(), ConditionError> {
    let parents = List(&[Symbol("ERROR")]);
    let arguments = [Symbol("PROBE"), parents, slots, Nil, defaults];
    call(runtime, ctx, (EXT, "DEFINE-CONDITION-CLASS", &arguments))??;
    Ok(())
}

/// Call `name` on an instance of a subclass of `parent` that has a report function, with
/// `invoker` answering every call into Lisp.
fn report_unhandled(
    name: &str,
    parent: &str,
    invoker: ConditionHandlerInvoker,
    printer: bool,
) -> Result<Result<Word, ObjectError>, ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let parents = List(&[Symbol(parent)]);
    let arguments = [Symbol("PROBE"), parents, Nil, Nil, Nil];
    let words = root_arguments(&runtime, &mut ctx, &arguments)?;
    let function = builtin(&runtime, &mut ctx, CL, "CONTINUE")?.as_word();
    words.get(3).ok_or(ObjectError::Layout)?.set(function);
    call_rooted(&runtime, &mut ctx, EXT, "DEFINE-CONDITION-CLASS", &words)?;
    if printer {
        let function = builtin(&runtime, &mut ctx, CL, "CONTINUE")?.as_word();
        runtime.define_function(&mut ctx, CL, "PRINC-TO-STRING", function)?;
    }
    let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));
    ctx.set_condition_handler_invoker(invoker);
    let probe: Call<'_> = (CL, "MAKE-CONDITION", &[Symbol("PROBE")]);
    let probe = call(&runtime, &mut ctx, probe)??;
    let probe = HeapRootedWord::new(&ctx, probe)?;
    let mut words = Vec::new();
    if name == "CERROR" {
        words.push(argument(&runtime, &mut ctx, Text("go on"))?);
    }
    words.push(probe);
    Ok(call_rooted(&runtime, &mut ctx, CL, name, &words))
}

#[test]
fn a_report_function_of_an_unhandled_condition_may_fail() -> Result<(), ConditionError> {
    for name in ["BREAK", "CERROR", "ERROR", "INVOKE-DEBUGGER"] {
        let outcome = report_unhandled(name, "ERROR", fail, false)?;
        assert_eq!(outcome, Err(ObjectError::Unsupported), "{name}");
        let outcome = report_unhandled(name, "ERROR", return_a_fixnum, true)?;
        assert_eq!(outcome, Err(ObjectError::Unsupported), "{name}");
        let outcome = report_unhandled(name, "ERROR", fail, true)?;
        assert_eq!(outcome, Err(ObjectError::TypeError), "{name}");
    }
    let outcome = report_unhandled("WARN", "WARNING", return_a_fixnum, true)?;
    assert_eq!(outcome, Ok(Word::NIL));
    let outcome = report_unhandled("WARN", "WARNING", fail, true)?;
    assert_eq!(outcome, Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn defining_a_condition_class_reports_each_failed_allocation() -> Result<(), ConditionError> {
    let parents = List(&[Symbol("ERROR")]);
    let arguments = [Symbol("PROBE"), parents, Nil, Nil, Nil];
    let (allocations, outcome) = sweep((EXT, "DEFINE-CONDITION-CLASS", &arguments), |_, _| Ok(()))?;
    assert!(allocations > 0);
    assert!(outcome.is_ok(), "{outcome:?}");
    let arguments = [Symbol("PROBE"), Nil, Nil, Nil, Nil];
    let (runtime, mut ctx) = with_restart()?;
    let outcome = call(
        &runtime,
        &mut ctx,
        (EXT, "DEFINE-CONDITION-CLASS", &arguments),
    )?;
    assert!(outcome.is_ok(), "{outcome:?}");
    for arguments in [
        [Fixnum(1), Nil, Nil, Nil, Nil],
        [Symbol("PROBE"), Fixnum(1), Nil, Nil, Nil],
        [Symbol("PROBE"), List(&[Fixnum(1)]), Nil, Nil, Nil],
        [
            Symbol("PROBE"),
            Cons(&Symbol("ERROR"), &Fixnum(1)),
            Nil,
            Nil,
            Nil,
        ],
    ] {
        let (runtime, mut ctx) = with_restart()?;
        let outcome = call(
            &runtime,
            &mut ctx,
            (EXT, "DEFINE-CONDITION-CLASS", &arguments),
        )?;
        assert!(outcome.is_err(), "{arguments:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_malformed_condition_class_is_an_error_when_instantiated() -> Result<(), ConditionError> {
    let keyword = Keyword("K");
    let declaration = Cons(&List(&[Keyword("K")]), &Nil);
    let named = Cons(&Symbol("S"), &declaration);
    let slot_lists = [
        Fixnum(1),
        List(&[Fixnum(1)]),
        List(&[Cons(&Symbol("S"), &Fixnum(1))]),
        List(&[Cons(&Symbol("S"), &Cons(&Fixnum(1), &Nil))]),
        List(&[named, Fixnum(1)]),
        Cons(&named, &Fixnum(1)),
    ];
    for slots in slot_lists {
        let (runtime, mut ctx) = with_restart()?;
        define_probe(&runtime, &mut ctx, slots, Nil)?;
        let made = call(
            &runtime,
            &mut ctx,
            (CL, "MAKE-CONDITION", &[Symbol("PROBE")]),
        )?;
        assert!(made.is_err(), "{slots:?}: {made:?}");
    }
    let default_lists = [
        Fixnum(1),
        List(&[Fixnum(1)]),
        List(&[Cons(&keyword, &Fixnum(1))]),
    ];
    for defaults in default_lists {
        let (runtime, mut ctx) = with_restart()?;
        with_fixnum_evaluator(&mut ctx);
        ctx.set_condition_handler_invoker(fail);
        define_probe(&runtime, &mut ctx, Nil, defaults)?;
        let made = call(
            &runtime,
            &mut ctx,
            (CL, "MAKE-CONDITION", &[Symbol("PROBE")]),
        )?;
        assert!(made.is_err(), "{defaults:?}: {made:?}");
    }
    let initform = List(&[Cons(&Symbol("S"), &Cons(&Nil, &Fixnum(1)))]);
    let (runtime, mut ctx) = with_restart()?;
    with_fixnum_evaluator(&mut ctx);
    ctx.set_condition_handler_invoker(fail);
    define_probe(&runtime, &mut ctx, initform, Nil)?;
    let made = call(
        &runtime,
        &mut ctx,
        (CL, "MAKE-CONDITION", &[Symbol("PROBE")]),
    )?;
    assert!(made.is_err(), "{made:?}");
    Ok(())
}

#[test]
fn instantiating_with_defaults_reports_each_failed_allocation() -> Result<(), ConditionError> {
    fn prepare(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ConditionError> {
        with_fixnum_evaluator(ctx);
        let slots = List(&[Cons(
            &Symbol("S"),
            &Cons(&List(&[Keyword("K")]), &Fixnum(1)),
        )]);
        let defaults = List(&[
            Cons(&Keyword("K"), &Fixnum(1)),
            Cons(&Keyword("L"), &Fixnum(1)),
        ]);
        define_probe(runtime, ctx, slots, defaults)
    }
    for arguments in [
        &[Symbol("PROBE")][..],
        &[Symbol("PROBE"), Keyword("K"), Fixnum(2)][..],
    ] {
        let failed = sweep_until_success((CL, "MAKE-CONDITION", arguments), prepare)?;
        assert!(failed > 0, "{arguments:?}");
    }
    Ok(())
}

#[test]
fn a_slot_read_without_a_slot_is_an_error() -> Result<(), ConditionError> {
    for slot in [Fixnum(-1), Symbol("S")] {
        let (runtime, mut ctx) = with_restart()?;
        let outcome = call(
            &runtime,
            &mut ctx,
            (EXT, "CONDITION-SLOT-REF", &[Condition, slot]),
        )?;
        assert!(outcome.is_err(), "{slot:?}: {outcome:?}");
    }
    let (runtime, mut ctx) = with_restart()?;
    let arguments = [Fixnum(1), Symbol("S")];
    let outcome = call(&runtime, &mut ctx, (EXT, "CONDITION-SLOT-REF", &arguments))?;
    assert!(outcome.is_err(), "{outcome:?}");
    Ok(())
}

#[test]
fn handler_types_report_each_failed_allocation_and_malformed_specifier()
-> Result<(), ConditionError> {
    fn with_typep(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ConditionError> {
        with_fixnum_evaluator(ctx);
        let function = builtin(runtime, ctx, CL, "CONTINUE")?.as_word();
        runtime.define_function(ctx, CL, "TYPEP", function)?;
        Ok(())
    }
    let compound = List(&[
        Symbol("AND"),
        List(&[Symbol("SATISFIES"), Symbol("IDENTITY")]),
        List(&[Symbol("NOT"), Symbol("INTEGER")]),
        List(&[Symbol("OR"), Symbol("ERROR"), Symbol("INTEGER")]),
    ]);
    for specifier in [compound, Symbol("INTEGER")] {
        let arguments = [specifier, Symbol("CAR")];
        let failed = sweep_until_success((EXT, "PUSH-HANDLER", &arguments), with_typep)?;
        assert!(failed > 0, "{specifier:?}");
        let conditions = List(&[specifier]);
        let handlers = List(&[Symbol("CAR")]);
        let arguments = [conditions, handlers];
        let failed = sweep_until_success((EXT, "PUSH-HANDLER-GROUP", &arguments), with_typep)?;
        assert!(failed > 0, "{specifier:?}");
        let (runtime, mut ctx) = with_restart()?;
        with_typep(&runtime, &mut ctx)?;
        call(
            &runtime,
            &mut ctx,
            (EXT, "PUSH-HANDLER", &[specifier, Symbol("CAR")]),
        )??;
        call(
            &runtime,
            &mut ctx,
            (CL, "SIGNAL", &[Symbol("SIMPLE-ERROR")]),
        )??;
        ctx.set_condition_handler_invoker(fail);
        let outcome = call(
            &runtime,
            &mut ctx,
            (CL, "SIGNAL", &[Symbol("SIMPLE-ERROR")]),
        )?;
        assert!(outcome.is_err(), "{specifier:?}: {outcome:?}");
    }
    for specifier in [
        Cons(&Symbol("AND"), &Fixnum(1)),
        List(&[Symbol("OR"), Symbol("ABSENT")]),
        Symbol("ABSENT"),
    ] {
        let (runtime, mut ctx) = with_restart()?;
        let arguments = [specifier, Symbol("CAR")];
        let outcome = call(&runtime, &mut ctx, (EXT, "PUSH-HANDLER", &arguments))?;
        assert!(outcome.is_err(), "{specifier:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn restart_tests_and_names_report_failures() -> Result<(), ConditionError> {
    for test in [Fixnum(1), Symbol("ABSENT"), Symbol("CAR")] {
        let (runtime, mut ctx) = with_restart()?;
        ctx.set_condition_handler_invoker(fail);
        let arguments = [Text("T"), Symbol("CAR"), Nil, Nil, test];
        call(&runtime, &mut ctx, (EXT, "PUSH-RESTART", &arguments))??;
        for name in ["COMPUTE-RESTARTS", "FIND-RESTART"] {
            let arguments: &[Argument<'_>] = if name == "FIND-RESTART" {
                &[Symbol("T")]
            } else {
                &[]
            };
            let outcome = call(&runtime, &mut ctx, (CL, name, arguments))?;
            assert!(outcome.is_err(), "{test:?} {name}: {outcome:?}");
        }
    }
    let (_, outcome) = sweep((CL, "COMPUTE-RESTARTS", &[Condition]), |_, _| Ok(()))?;
    assert!(outcome.is_ok(), "{outcome:?}");
    Ok(())
}

#[test]
fn warnings_and_slot_readers_report_each_failed_allocation() -> Result<(), ConditionError> {
    fn with_stream(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ConditionError> {
        with_fixnum_evaluator(ctx);
        let function = builtin(runtime, ctx, CL, "CONTINUE")?.as_word();
        runtime.define_function(ctx, CL, "WRITE-STRING", function)?;
        let variable = intern(runtime, ctx, CL, "*ERROR-OUTPUT*")?;
        set_symbol_value(ctx, variable, Word::NIL)?;
        Ok(())
    }
    for arguments in [&[Text("x")][..], &[Symbol("SIMPLE-WARNING")][..]] {
        let failed = sweep_until_success((CL, "WARN", arguments), with_stream)?;
        assert!(failed > 0, "{arguments:?}");
    }
    let (runtime, mut ctx) = with_restart()?;
    with_stream(&runtime, &mut ctx)?;
    ctx.set_condition_handler_invoker(fail);
    let outcome = call(&runtime, &mut ctx, (CL, "WARN", &[Text("x")]))?;
    assert!(outcome.is_err(), "{outcome:?}");
    for name in [
        "CELL-ERROR-NAME",
        "UNBOUND-SLOT-INSTANCE",
        "TYPE-ERROR-DATUM",
    ] {
        let (_, outcome) = sweep((CL, name, &[Condition]), forget_common_lisp)?;
        assert!(outcome.is_err(), "{name}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn unhandled_errors_without_a_report_stop_execution() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 2] = [
        (CL, "ERROR", &[Symbol("SIMPLE-ERROR")]),
        (CL, "CERROR", &[Text("go on"), Symbol("SIMPLE-ERROR")]),
    ];
    for case in calls {
        let (runtime, mut ctx) = with_restart()?;
        let outcome = call(&runtime, &mut ctx, case)?;
        assert_eq!(outcome, Err(ObjectError::Unsupported), "{case:?}");
    }
    Ok(())
}

#[test]
fn pushing_handlers_reports_bad_arguments_and_a_broken_chain() -> Result<(), ConditionError> {
    let error = List(&[Symbol("ERROR")]);
    let car = List(&[Symbol("CAR")]);
    let two = List(&[Symbol("ERROR"), Symbol("ERROR")]);
    let (runtime, mut ctx) = with_restart()?;
    // Only the conditions are registered, so there is no `TYPEP` for other specifiers.
    for case in [
        (EXT, "PUSH-HANDLER-GROUP", &[two, car][..]),
        (EXT, "PUSH-HANDLER", &[Symbol("INTEGER"), Symbol("CAR")][..]),
    ] {
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
    }
    ctx.set_condition_handler_head(Word::fixnum(1));
    for case in [
        (EXT, "PUSH-HANDLER", &[Symbol("ERROR"), Symbol("CAR")][..]),
        (EXT, "PUSH-HANDLER-GROUP", &[error, car][..]),
    ] {
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_first_handler_that_cannot_be_allocated_leaves_no_chain() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = unregistered()?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    let class = condition_class(&mut ctx, &runtime, "ERROR").ok_or(ObjectError::Layout)?;
    fail_allocation_after(&mut ctx, 0)?;
    let pushed = push_handler(&mut ctx, &runtime, class, Word::NIL);
    fail_allocation_after(&mut ctx, usize::MAX)?;
    assert!(pushed.is_err());
    assert_eq!(ctx.condition_handler_head(), Word::NIL);
    Ok(())
}

#[test]
fn a_truncated_record_stops_a_signal_and_a_push() -> Result<(), ConditionError> {
    // Tag 0 marks a handler record and tag 1 a restart record.
    for tag in [Word::fixnum(0), Word::fixnum(1)] {
        let (runtime, mut ctx) = with_restart()?;
        let record = make_simple_vector(&mut ctx, &runtime, &[tag])?;
        ctx.set_condition_handler_head(record);
        let signaled = call(&runtime, &mut ctx, (CL, "SIGNAL", &[Condition]))?;
        assert!(signaled.is_err(), "{tag:?}: {signaled:?}");
        let arguments = [Symbol("ERROR"), Symbol("CAR")];
        let pushed = call(&runtime, &mut ctx, (EXT, "PUSH-HANDLER", &arguments))?;
        assert!(pushed.is_err(), "{tag:?}: {pushed:?}");
    }
    Ok(())
}

#[test]
fn a_malformed_type_test_record_is_an_error_when_signaled() -> Result<(), ConditionError> {
    let dotted_satisfies = Cons(&Symbol("SATISFIES"), &Fixnum(1));
    for specifier in [
        dotted_satisfies,
        Cons(&Symbol("AND"), &Fixnum(1)),
        List(&[Symbol("AND"), dotted_satisfies]),
    ] {
        let (runtime, mut ctx) = with_restart()?;
        with_fixnum_evaluator(&mut ctx);
        let test = argument(&runtime, &mut ctx, Cons(&Nil, &specifier))?;
        let class = ConditionClass::from_word(test.get());
        push_handler(&mut ctx, &runtime, class, Word::NIL)?;
        let outcome = call(&runtime, &mut ctx, (CL, "SIGNAL", &[Condition]))?;
        assert!(outcome.is_err(), "{specifier:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_class_with_a_broken_superclass_is_an_error() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    define_probe(&runtime, &mut ctx, Nil, Nil)?;
    let arguments = [Symbol("HEIR"), List(&[Symbol("PROBE")]), Nil, Nil, Nil];
    call(
        &runtime,
        &mut ctx,
        (EXT, "DEFINE-CONDITION-CLASS", &arguments),
    )??;
    let class = condition_class(&mut ctx, &runtime, "PROBE").ok_or(ObjectError::Layout)?;
    let class = HeapRootedWord::new(&ctx, class.as_word())?;
    let made = call(
        &runtime,
        &mut ctx,
        (CL, "MAKE-CONDITION", &[Symbol("HEIR")]),
    )??;
    let made = HeapRootedWord::new(&ctx, made)?;
    let handled = condition_class(&mut ctx, &runtime, "WARNING").ok_or(ObjectError::Layout)?;
    // The superclass follows the name in a class descriptor.
    simple_vector_set(&mut ctx, class.get(), 1, Word::fixnum(1))?;

    for name in ["PROBE", "HEIR"] {
        let again = call(&runtime, &mut ctx, (CL, "MAKE-CONDITION", &[Symbol(name)]))?;
        assert!(again.is_err(), "{name}: {again:?}");
    }
    assert!(signal(&mut ctx, made.get()).is_err());
    push_handler(&mut ctx, &runtime, handled, Word::NIL)?;
    assert!(signal(&mut ctx, made.get()).is_err());
    Ok(())
}

/// A class descriptor that holds `slots`: a name, a superclass, and slot specs.
fn descriptor(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    slots: &[Argument<'_>],
) -> Result<HeapRootedWord, ConditionError> {
    let slots = root_arguments(runtime, ctx, slots)?;
    let words = slots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let class = make_simple_vector(ctx, runtime, &words)?;
    Ok(HeapRootedWord::new(ctx, class)?)
}

/// Read the slot `S` of an instance of `class`.
fn read_slot_of(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    class: &HeapRootedWord,
) -> Result<Result<Word, ObjectError>, ConditionError> {
    let name = argument(runtime, ctx, Symbol("S"))?;
    let instance = make_instance(ctx, runtime, class.get(), &[])?;
    let instance = HeapRootedWord::new(ctx, instance.as_word())?;
    let arguments = [instance, name];
    let outcome = call_rooted(runtime, ctx, EXT, "CONDITION-SLOT-REF", &arguments);
    Ok(outcome)
}

#[test]
fn an_unregistered_thread_cannot_push_a_handler() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    let class = ConditionClass::from_word(Word::NIL);
    let pushed = push_handler(&mut ctx, &runtime, class, Word::NIL);
    assert!(pushed.is_err(), "{pushed:?}");
    assert_eq!(ctx.condition_handler_head(), Word::NIL);
    Ok(())
}

#[test]
fn a_restart_instance_without_its_slots_is_an_error() -> Result<(), ConditionError> {
    let calls: [Call<'_>; 4] = [
        (CL, "SIGNAL", &[Condition]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Restart]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Restarts]),
        (EXT, "DISSOCIATE-RESTARTS", &[Restarts]),
    ];
    for case in calls {
        let (runtime, mut ctx) = with_restart()?;
        let restart = ctx.condition_handler_head();
        let class = instance_class(&ctx, Instance::from_word(restart))?;
        let restart = make_instance(&mut ctx, &runtime, class, &[Word::NIL])?;
        ctx.set_condition_handler_head(restart.as_word());
        let outcome = call(&runtime, &mut ctx, case)?;
        assert!(outcome.is_err(), "{case:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_handler_behind_a_restart_without_a_depth_is_not_run() -> Result<(), ConditionError> {
    for is_type_test in [false, true] {
        let (runtime, mut ctx) = with_restart()?;
        with_fixnum_evaluator(&mut ctx);
        let condition = argument(&runtime, &mut ctx, Condition)?;
        let test = argument(&runtime, &mut ctx, Cons(&Nil, &Symbol("INTEGER")))?;
        let class = if is_type_test {
            ConditionClass::from_word(test.get())
        } else {
            condition_class(&mut ctx, &runtime, "ERROR").ok_or(ObjectError::Layout)?
        };
        push_handler(&mut ctx, &runtime, class, Word::NIL)?;
        // The previous record is the last slot, so the depth after it is missing.
        let mut slots = vec![Word::NIL; 5];
        slots.push(ctx.condition_handler_head());
        let restart = make_instance(&mut ctx, &runtime, Word::fixnum(1), &slots)?;
        ctx.set_condition_handler_head(restart.as_word());
        let matched = signal_matched(&mut ctx, condition.get());
        assert!(matched.is_err(), "{is_type_test}: {matched:?}");
    }
    Ok(())
}

#[test]
fn an_instance_of_a_class_with_a_broken_superclass_is_an_error() -> Result<(), ConditionError> {
    for superclass in [Cons(&Fixnum(1), &Fixnum(1)), Fixnum(1)] {
        let (runtime, mut ctx) = with_restart()?;
        let class = descriptor(&runtime, &mut ctx, &[Nil, superclass, Nil])?;
        let read = read_slot_of(&runtime, &mut ctx, &class)?;
        assert!(read.is_err(), "{superclass:?}: {read:?}");
        let handled = condition_class(&mut ctx, &runtime, "ERROR").ok_or(ObjectError::Layout)?;
        push_handler(&mut ctx, &runtime, handled, Word::NIL)?;
        let instance = make_instance(&mut ctx, &runtime, class.get(), &[])?;
        let matched = signal_matched(&mut ctx, instance.as_word());
        assert!(matched.is_err(), "{superclass:?}: {matched:?}");
    }
    Ok(())
}

#[test]
fn a_slot_read_through_a_broken_ancestor_is_an_error() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    let without_slots = descriptor(&runtime, &mut ctx, &[Nil, Nil])?;
    let read = read_slot_of(&runtime, &mut ctx, &without_slots)?;
    assert!(read.is_err(), "{read:?}");

    let dotted = Cons(&Fixnum(1), &Fixnum(1));
    let parent = descriptor(&runtime, &mut ctx, &[Text("CONDITION"), dotted, Nil])?;
    let class = descriptor(&runtime, &mut ctx, &[Nil, Nil, Nil])?;
    simple_vector_set(&mut ctx, class.get(), 1, parent.get())?;
    let read = read_slot_of(&runtime, &mut ctx, &class)?;
    assert!(read.is_err(), "{read:?}");
    Ok(())
}

#[test]
fn a_broken_second_superclass_is_an_error_when_instantiated() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    define_probe(&runtime, &mut ctx, Nil, Nil)?;
    let broken = argument(&runtime, &mut ctx, List(&[Fixnum(1)]))?;
    let error = condition_class(&mut ctx, &runtime, "ERROR").ok_or(ObjectError::Layout)?;
    let parents = make_cons(&mut ctx, &runtime, error.as_word(), broken.get())?;
    let parents = HeapRootedWord::new(&ctx, parents)?;
    let class = condition_class(&mut ctx, &runtime, "PROBE").ok_or(ObjectError::Layout)?;
    simple_vector_set(&mut ctx, class.as_word(), 1, parents.get())?;
    let arguments = [Symbol("PROBE")];
    let made = call(&runtime, &mut ctx, (CL, "MAKE-CONDITION", &arguments))?;
    assert!(made.is_err(), "{made:?}");
    Ok(())
}

/// Define `PROBE` with `slots`, then define it again with `arguments`. Return whether both
/// definitions share a descriptor.
fn redefine_probe(
    slots: Argument<'_>,
    arguments: &[Argument<'_>],
) -> Result<Result<bool, ObjectError>, ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    define_probe(&runtime, &mut ctx, slots, Nil)?;
    let old = condition_class(&mut ctx, &runtime, "PROBE").ok_or(ObjectError::Layout)?;
    let old = HeapRootedWord::new(&ctx, old.as_word())?;
    let case: Call<'_> = (EXT, "DEFINE-CONDITION-CLASS", arguments);
    if let Err(error) = call(&runtime, &mut ctx, case)? {
        return Ok(Err(error));
    }
    let new = condition_class(&mut ctx, &runtime, "PROBE").ok_or(ObjectError::Layout)?;
    Ok(Ok(new.as_word() == old.get()))
}

#[test]
fn a_redefinition_shares_the_descriptor_of_the_same_shape() -> Result<(), ConditionError> {
    let parents = List(&[Symbol("ERROR")]);
    let two_parents = List(&[Symbol("ERROR"), Symbol("WARNING")]);
    for (symbol, parents, shared) in [
        (Symbol("PROBE"), parents, true),
        (Symbol("PROBE"), List(&[Symbol("WARNING")]), false),
        (Symbol("PROBE"), two_parents, false),
        (Keyword("PROBE"), parents, false),
    ] {
        let outcome = redefine_probe(Nil, &[symbol, parents, Nil, Nil, Nil])?;
        assert_eq!(outcome, Ok(shared), "{symbol:?} {parents:?}");
    }
    Ok(())
}

#[test]
fn a_redefinition_with_malformed_slots_is_an_error() -> Result<(), ConditionError> {
    let slots = List(&[List(&[Symbol("S"), Nil])]);
    let improper = Fixnum(1);
    let unnamed = List(&[Fixnum(1)]);
    let parents = List(&[Symbol("ERROR")]);
    for (old, new) in [
        (improper, slots),
        (unnamed, slots),
        (slots, improper),
        (slots, unnamed),
    ] {
        let outcome = redefine_probe(old, &[Symbol("PROBE"), parents, new, Nil, Nil])?;
        assert!(outcome.is_err(), "{old:?} {new:?}: {outcome:?}");
    }
    Ok(())
}

#[test]
fn a_redefinition_of_a_class_with_broken_superclasses_is_an_error() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    define_probe(&runtime, &mut ctx, Nil, Nil)?;
    let dotted = argument(&runtime, &mut ctx, Cons(&Fixnum(1), &Fixnum(1)))?;
    let class = condition_class(&mut ctx, &runtime, "PROBE").ok_or(ObjectError::Layout)?;
    simple_vector_set(&mut ctx, class.as_word(), 1, dotted.get())?;
    let again = define_probe(&runtime, &mut ctx, Nil, Nil);
    assert!(again.is_err(), "{again:?}");
    Ok(())
}
