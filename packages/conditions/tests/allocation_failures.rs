//! Allocation failures, malformed records, and failing callbacks at the condition-system
//! entry points.

use std::ptr::NonNull;

use ncl_conditions::{
    ConditionError, compute_restarts, condition_class, find_restart, make_condition, pop_cleanup,
    push_cleanup, push_handler, push_restart,
};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, StorageCondition, ThreadContext,
    Word, make_cons, make_simple_vector, make_string, set_symbol_value, simple_vector_set,
    symbol_value,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds every sweep; registration is the longest at a few allocations per symbol.
const ALLOCATION_LIMIT: usize = 8192;
/// Slots of a restart record, in the order `push_restart` writes them.
const NAME: usize = 1;
const INTERACTIVE: usize = 4;
const CONDITIONS: usize = 8;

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
}

use Argument::{Condition, Fixnum, Keyword, Restart, Restarts, Symbol, Text};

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
    ncl_conditions::register(&runtime)?;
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
        let (runtime, mut ctx) = with_restart()?;
        let words = root_arguments(&runtime, &mut ctx, arguments)?;
        prepare(&runtime, &mut ctx)?;
        fail_allocation_after(&mut ctx, count)?;
        let outcome = call_rooted(&runtime, &mut ctx, package, name, &words);
        fail_allocation_after(&mut ctx, usize::MAX)?;
        if outcome != Err(EXHAUSTED) {
            return Ok((count, outcome));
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
    _runtime: NonNull<()>,
    _ctx: &mut ThreadContext,
    _function: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(3))
}

const fn fail(
    _runtime: NonNull<()>,
    _ctx: &mut ThreadContext,
    _function: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

#[test]
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let (runtime, mut ctx) = unregistered()?;
        fail_allocation_after(&mut ctx, count)?;
        let outcome = ncl_conditions::register(&runtime);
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
    let calls: [Call<'_>; 19] = [
        (CL, "MAKE-CONDITION", &[Fixnum(1)]),
        (CL, "MAKE-CONDITION", &[Symbol("CAR")]),
        (CL, "SIGNAL", &[Fixnum(1)]),
        (CL, "SIGNAL", &[Symbol("CAR")]),
        (CL, "WARN", &[Fixnum(1)]),
        (CL, "ERROR", &[Fixnum(1)]),
        (CL, "INVALID-METHOD-ERROR", &[Fixnum(0), Fixnum(1)]),
        (CL, "CERROR", &[Text("go on"), Fixnum(1)]),
        (CL, "BREAK", &[Fixnum(1)]),
        (CL, "INVOKE-RESTART", &[Fixnum(1)]),
        (CL, "INVOKE-RESTART", &[Symbol("ABSENT")]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Fixnum(1)]),
        (CL, "INVOKE-RESTART-INTERACTIVELY", &[Symbol("ABSENT")]),
        (CL, "RESTART-NAME", &[Fixnum(1)]),
        (CL, "TYPE-ERROR-DATUM", &[Fixnum(1)]),
        (CL, "CELL-ERROR-NAME", &[Fixnum(1)]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Fixnum(1)]),
        (EXT, "ASSOCIATE-RESTARTS", &[Condition, Condition]),
        (EXT, "DISSOCIATE-RESTARTS", &[Fixnum(1)]),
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
    simple_vector_set(&mut ctx, restart, CONDITIONS, Word::fixnum(1))?;
    let calls: [Call<'_>; 3] = [
        (CL, "FIND-RESTART", &[Symbol("R"), Condition]),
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
    // Tag 0 marks a handler record and tag 1 a restart record.
    let records = [
        vec![Word::fixnum(0)],
        vec![Word::fixnum(1)],
        vec![Word::fixnum(1), name.get()],
        vec![Word::fixnum(1), other.get()],
    ];
    for slots in records {
        let record = make_simple_vector(&mut ctx, &runtime, &slots)?;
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
    simple_vector_set(&mut ctx, restart, NAME, Word::NIL)?;
    assert_eq!(
        call(&runtime, &mut ctx, (CL, "RESTART-NAME", &[Restart]))?,
        Ok(Word::NIL)
    );
    simple_vector_set(&mut ctx, restart, NAME, Word::fixnum(1))?;
    assert!(call(&runtime, &mut ctx, (CL, "RESTART-NAME", &[Restart]))?.is_err());
    assert!(call(&runtime, &mut ctx, (CL, "FIND-RESTART", &[Symbol("R")]))?.is_err());
    Ok(())
}

#[test]
fn an_interactive_function_must_be_callable_and_return_a_list() -> Result<(), ConditionError> {
    let (runtime, mut ctx) = with_restart()?;
    ctx.set_evaluator_runtime(NonNull::<()>::dangling().as_ptr());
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
        simple_vector_set(&mut ctx, restart, INTERACTIVE, designator)?;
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
        ctx.set_evaluator_runtime(NonNull::<()>::dangling().as_ptr());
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
    ctx.set_evaluator_runtime(NonNull::<()>::dangling().as_ptr());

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
