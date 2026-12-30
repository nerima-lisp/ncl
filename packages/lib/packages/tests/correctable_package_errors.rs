//! `PACKAGE-ERROR`s that offer a `CONTINUE` restart, and what continuing does.

use ncl_conditions::{condition_class, invoke_restart_by_name, pop_handler, push_handler};
use ncl_object::package::{EXTERNAL, INTERNAL, SHADOWING, USE_LIST, USED_BY};
use ncl_object::{
    FindStatus, FunctionObject, HeapRootedWord, Instance, LispError, ObjectError, Package, Runtime,
    ThreadContext, Word, car, cdr, make_cons, make_string, put, slot_ref,
};
use ncl_packages::{PackageListOperations, PackageOperations};

/// What the handler does with the condition.
#[derive(Clone, Copy, Debug)]
enum Answer {
    Continue,
    Transfer,
    Decline,
    Fail,
    /// Continue after locking a package.
    Lock(&'static str),
    /// Continue, with one allocation of the operation failing after this many.
    Exhaust(usize),
    ExhaustOnContinue,
}

/// Act on the answer that the handler word encodes, then collect.
fn respond(ctx: &mut ThreadContext, handler: Word, _: &[Word]) -> Result<Word, ObjectError> {
    if handler == Word::fixnum(1) {
        ctx.set_non_local_exit(true);
    } else if handler == Word::fixnum(2) {
        return Err(ObjectError::ControlError);
    } else if handler != Word::NIL {
        let mut handler = handler;
        if handler.is_cons() {
            Package::from_word(cdr(ctx, handler)?).set_locked(ctx, true)?;
            handler = car(ctx, handler)?;
        }
        let marker =
            invoke_restart_by_name(ctx, handler, &[]).map_err(|_| ObjectError::ControlError)?;
        ctx.set_values(&[marker]);
    }
    ctx.collect(true)?;
    Ok(Word::NIL)
}

fn respond_and_exhaust(
    ctx: &mut ThreadContext,
    handler: Word,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let result = respond(ctx, handler, args)?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    Ok(result)
}

fn start() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let _ = ctx.replace_evaluator_access(Some(std::rc::Rc::new(())));
    ctx.set_condition_handler_invoker(respond);
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
    answer: Answer,
) -> Result<Word, ObjectError> {
    let args = args
        .iter()
        .map(|word| HeapRootedWord::new(ctx, *word))
        .collect::<Result<Vec<_>, _>>()?;
    let handler = match answer {
        Answer::Continue | Answer::Exhaust(_) | Answer::ExhaustOnContinue => {
            string(ctx, runtime, "CONTINUE")?
        }
        Answer::Lock(name) => {
            let restart = string(ctx, runtime, "CONTINUE")?;
            let locked = package(ctx, runtime, name)?.as_word();
            make_cons(ctx, runtime, restart, locked)?
        }
        Answer::Transfer => Word::fixnum(1),
        Answer::Fail => Word::fixnum(2),
        Answer::Decline => Word::NIL,
    };
    let class = condition_class(ctx, runtime, "PACKAGE-ERROR").ok_or(ObjectError::Layout)?;
    let chain = push_handler(ctx, runtime, class, handler).map_err(|_| ObjectError::Layout)?;
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let args = args.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let function = FunctionObject::try_from(function)?;
    if let Answer::Exhaust(count) = answer {
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
    }
    if matches!(answer, Answer::ExhaustOnContinue) {
        ctx.set_condition_handler_invoker(respond_and_exhaust);
    }
    let result = runtime.call_builtin(ctx, function, &args);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    ctx.set_condition_handler_invoker(respond);
    pop_handler(ctx, runtime, chain);
    result
}

fn failed_export_preserves_symbol(inherited: bool) -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    for name in ["FAIL-OWNER", "FAIL-TARGET"] {
        runtime.ensure_package(&mut ctx, name)?;
    }
    let owner = package(&ctx, &runtime, "FAIL-OWNER")?;
    owner.intern(&mut ctx, &runtime, "X")?;
    let name = string(&mut ctx, &runtime, "X")?;
    package(&ctx, &runtime, "FAIL-OWNER")?.export(&mut ctx, &runtime, name)?;
    if inherited {
        let owner = package(&ctx, &runtime, "FAIL-OWNER")?.as_word();
        package(&ctx, &runtime, "FAIL-TARGET")?.use_package(&mut ctx, &runtime, owner)?;
    }
    for index in 0..6 {
        let name = format!("S{index}");
        package(&ctx, &runtime, "FAIL-TARGET")?.intern(&mut ctx, &runtime, &name)?;
        let name = string(&mut ctx, &runtime, &name)?;
        package(&ctx, &runtime, "FAIL-TARGET")?.export(&mut ctx, &runtime, name)?;
    }
    let symbol = found(&mut ctx, &runtime, "FAIL-OWNER", "X")?
        .ok_or(ObjectError::Layout)?
        .0;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let target = package(&ctx, &runtime, "FAIL-TARGET")?.as_word();
    let expected = if inherited {
        Some(FindStatus::Inherited)
    } else {
        None
    };
    assert_eq!(
        found(&mut ctx, &runtime, "FAIL-TARGET", "X")?.map(|(_, status)| status),
        expected
    );
    let answer = if inherited {
        Answer::Exhaust(0)
    } else {
        Answer::ExhaustOnContinue
    };
    let result = call(
        &mut ctx,
        &runtime,
        "EXPORT",
        &[symbol.get(), target],
        answer,
    );
    assert_eq!(
        result,
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    assert_eq!(
        found(&mut ctx, &runtime, "FAIL-TARGET", "X")?.map(|(_, status)| status),
        expected
    );
    Ok(())
}

#[test]
fn failed_export_preserves_inherited_symbol() -> Result<(), ObjectError> {
    failed_export_preserves_symbol(true)
}

#[test]
fn failed_export_preserves_inaccessible_symbol() -> Result<(), ObjectError> {
    failed_export_preserves_symbol(false)
}

#[test]
fn failed_export_preserves_a_present_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    runtime.ensure_package(&mut ctx, "PRESENT-TARGET")?;
    for index in 0..6 {
        let text = format!("S{index}");
        package(&ctx, &runtime, "PRESENT-TARGET")?.intern(&mut ctx, &runtime, &text)?;
        let name = string(&mut ctx, &runtime, &text)?;
        package(&ctx, &runtime, "PRESENT-TARGET")?.export(&mut ctx, &runtime, name)?;
    }
    let (symbol, _) = package(&ctx, &runtime, "PRESENT-TARGET")?.intern(&mut ctx, &runtime, "X")?;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let target = package(&ctx, &runtime, "PRESENT-TARGET")?.as_word();
    assert_eq!(
        call(
            &mut ctx,
            &runtime,
            "EXPORT",
            &[symbol.get(), target],
            Answer::Exhaust(0)
        ),
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    assert_eq!(
        found(&mut ctx, &runtime, "PRESENT-TARGET", "X")?,
        Some((symbol.get(), FindStatus::Internal))
    );
    Ok(())
}

#[test]
fn exporting_an_uninterned_symbol_sets_its_home_only_after_insertion() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    runtime.ensure_package(&mut ctx, "HOME-TARGET")?;
    for index in 0..6 {
        let text = format!("S{index}");
        package(&ctx, &runtime, "HOME-TARGET")?.intern(&mut ctx, &runtime, &text)?;
        let name = string(&mut ctx, &runtime, &text)?;
        package(&ctx, &runtime, "HOME-TARGET")?.export(&mut ctx, &runtime, name)?;
    }
    let name = string(&mut ctx, &runtime, "UNINTERNED")?;
    let symbol = ncl_object::make_symbol(&mut ctx, &runtime, name)?;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let target = package(&ctx, &runtime, "HOME-TARGET")?.as_word();
    let target = HeapRootedWord::new(&ctx, target)?;
    assert_eq!(
        call(
            &mut ctx,
            &runtime,
            "EXPORT",
            &[symbol.get(), target.get()],
            Answer::ExhaustOnContinue
        ),
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    assert_eq!(ncl_object::symbol_package(&ctx, symbol.get())?, Word::NIL);
    assert_eq!(
        found(&mut ctx, &runtime, "HOME-TARGET", "UNINTERNED")?,
        None
    );
    call(
        &mut ctx,
        &runtime,
        "EXPORT",
        &[symbol.get(), target.get()],
        Answer::Continue,
    )?;
    assert_eq!(
        ncl_object::symbol_package(&ctx, symbol.get())?,
        target.get()
    );
    assert_eq!(
        found(&mut ctx, &runtime, "HOME-TARGET", "UNINTERNED")?,
        Some((symbol.get(), FindStatus::External))
    );
    Ok(())
}

fn package(ctx: &ThreadContext, runtime: &Runtime, name: &str) -> Result<Package, ObjectError> {
    runtime
        .find_package(ctx, name)
        .map(Package::from_word)
        .ok_or(ObjectError::Layout)
}

fn found(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package_name: &str,
    name: &str,
) -> Result<Option<(Word, FindStatus)>, ObjectError> {
    package(ctx, runtime, package_name)?.find_symbol_by_name(ctx, name)
}

/// Every package that [`populate`] makes.
const PACKAGES: [&str; 5] = [
    "CORRECT-HOME",
    "CORRECT-TARGET",
    "CORRECT-USER",
    "CORRECT-ONE",
    "CORRECT-TWO",
];

/// `CORRECT-USER` uses `CORRECT-TARGET`, which uses `CORRECT-ONE` and `CORRECT-TWO`.
///
/// Each symbol name is a different symbol in every package that interns it. `QUX` and `ZOT` are
/// external except the `ZOT` of the target, which shadows the two that it would inherit.
fn populate(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for name in PACKAGES {
        runtime.ensure_package(ctx, name)?;
    }
    for (name, symbol) in [
        ("CORRECT-HOME", "FOO"),
        ("CORRECT-TARGET", "FOO"),
        ("CORRECT-HOME", "BAR"),
        ("CORRECT-TARGET", "BAZ"),
        ("CORRECT-USER", "BAZ"),
    ] {
        package(ctx, runtime, name)?.intern(ctx, runtime, symbol)?;
    }
    for (name, symbol) in [
        ("CORRECT-HOME", "QUX"),
        ("CORRECT-TARGET", "QUX"),
        ("CORRECT-ONE", "ZOT"),
        ("CORRECT-TWO", "ZOT"),
    ] {
        package(ctx, runtime, name)?.intern(ctx, runtime, symbol)?;
        let symbol = string(ctx, runtime, symbol)?;
        package(ctx, runtime, name)?.export(ctx, runtime, symbol)?;
    }
    let shadowing = string(ctx, runtime, "ZOT")?;
    package(ctx, runtime, "CORRECT-TARGET")?.shadow(ctx, runtime, shadowing)?;
    for (user, used) in [
        ("CORRECT-TARGET", "CORRECT-ONE"),
        ("CORRECT-TARGET", "CORRECT-TWO"),
        ("CORRECT-USER", "CORRECT-TARGET"),
    ] {
        let used = package(ctx, runtime, used)?.as_word();
        package(ctx, runtime, user)?.use_package(ctx, runtime, used)?;
    }
    Ok(())
}

/// The calls that signal a correctable error about `CORRECT-TARGET` after [`populate`].
const OPERATIONS: [&str; 10] = [
    "MAKE-PACKAGE",
    "MAKE-PACKAGE-NICKNAME",
    "MAKE-PACKAGE-USE",
    "DELETE-PACKAGE",
    "IMPORT",
    "EXPORT",
    "EXPORT-CONFLICT",
    "EXPORT-USER",
    "USE-PACKAGE",
    "UNINTERN",
];

fn pair(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: &str,
    second: &str,
) -> Result<Word, ObjectError> {
    let second = string(ctx, runtime, second)?;
    let names = make_cons(ctx, runtime, second, Word::NIL)?;
    let first = string(ctx, runtime, first)?;
    make_cons(ctx, runtime, first, names)
}

fn operate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operation: &str,
    answer: Answer,
) -> Result<Word, ObjectError> {
    let target = string(ctx, runtime, "CORRECT-TARGET")?;
    let option = match operation {
        "MAKE-PACKAGE-NICKNAME" => Some(("NICKNAMES", ["CORRECT-TARGET", "CORRECT-FREE"])),
        "MAKE-PACKAGE-USE" => Some(("USE", ["CORRECT-HOME", "CORRECT-TARGET"])),
        _ => None,
    };
    if let Some((key, [first, second])) = option {
        let names = pair(ctx, runtime, first, second)?;
        let name = string(ctx, runtime, "CORRECT-NEW")?;
        let key = string(ctx, runtime, key)?;
        return call(ctx, runtime, "MAKE-PACKAGE", &[name, key, names], answer);
    }
    let designator = match operation {
        "USE-PACKAGE" => Some("CORRECT-HOME"),
        _ => None,
    };
    if let Some(designator) = designator {
        let designator = string(ctx, runtime, designator)?;
        return call(ctx, runtime, operation, &[designator, target], answer);
    }
    let symbol = match operation {
        "IMPORT" | "EXPORT-CONFLICT" => Some(("CORRECT-HOME", "FOO")),
        "EXPORT" => Some(("CORRECT-HOME", "BAR")),
        "EXPORT-USER" => Some(("CORRECT-TARGET", "BAZ")),
        "UNEXPORT" => Some(("CORRECT-TARGET", "QUX")),
        "UNINTERN" => Some(("CORRECT-TARGET", "ZOT")),
        _ => None,
    };
    let Some((home, symbol)) = symbol else {
        return call(ctx, runtime, operation, &[target], answer);
    };
    let symbol = found(ctx, runtime, home, symbol)?
        .ok_or(ObjectError::Layout)?
        .0;
    let operator = operation
        .split_once('-')
        .map_or(operation, |(operator, _)| operator);
    call(ctx, runtime, operator, &[symbol, target], answer)
}

fn length(ctx: &ThreadContext, mut list: Word) -> Result<usize, ObjectError> {
    let mut length = 0;
    while list != Word::NIL {
        length += 1;
        list = cdr(ctx, list)?;
    }
    Ok(length)
}

/// The length of each package's use list and shadowing list, whether `CORRECT-NEW` exists, and
/// the status of each symbol name in each package.
type State = (Vec<(usize, usize)>, bool, Vec<Option<FindStatus>>);

/// The observable state that a rejected operation must leave alone.
fn state(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<State, ObjectError> {
    let mut lists = Vec::new();
    let mut statuses = Vec::new();
    for name in PACKAGES {
        let package = package(ctx, runtime, name)?;
        let used = length(ctx, package.use_list(ctx)?)?;
        lists.push((used, length(ctx, package.shadowing_symbols(ctx)?)?));
        for symbol in ["FOO", "BAR", "BAZ", "QUX", "ZOT"] {
            statuses.push(found(ctx, runtime, name, symbol)?.map(|(_, status)| status));
        }
    }
    Ok((
        lists,
        runtime.find_package(ctx, "CORRECT-NEW").is_some(),
        statuses,
    ))
}

/// Check that `package` has `symbol` present, with `status`, as its latest shadowing symbol.
fn assert_kept(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package_name: &str,
    symbol: (&str, Word),
    status: FindStatus,
) -> Result<(), ObjectError> {
    let (name, symbol) = symbol;
    assert_eq!(
        found(ctx, runtime, package_name, name)?,
        Some((symbol, status)),
        "{package_name}::{name}"
    );
    let shadowing = package(ctx, runtime, package_name)?.shadowing_symbols(ctx)?;
    assert_eq!(car(ctx, shadowing)?, symbol, "{package_name}::{name}");
    Ok(())
}

#[test]
fn a_transfer_out_of_the_handler_stops_the_operation() -> Result<(), ObjectError> {
    for operation in OPERATIONS {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        let before = state(&mut ctx, &runtime)?;
        assert_eq!(
            operate(&mut ctx, &runtime, operation, Answer::Transfer),
            Err(ObjectError::NonLocalExit),
            "{operation}"
        );
        assert!(ctx.take_non_local_exit(), "{operation}");
        assert_eq!(state(&mut ctx, &runtime)?, before, "{operation}");
    }
    Ok(())
}

#[test]
fn a_declined_error_is_reported_with_its_package() -> Result<(), ObjectError> {
    for operation in OPERATIONS {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        let before = state(&mut ctx, &runtime)?;
        assert_eq!(
            operate(&mut ctx, &runtime, operation, Answer::Decline),
            Err(ObjectError::PackageConflict),
            "{operation}"
        );
        assert!(!ctx.is_unwinding(), "{operation}");
        let condition = ctx.take_pending_condition().ok_or(ObjectError::Layout)?;
        assert_eq!(
            slot_ref(&ctx, Instance::from_word(condition), 0)?,
            package(&ctx, &runtime, "CORRECT-TARGET")?.as_word(),
            "{operation}"
        );
        assert_eq!(state(&mut ctx, &runtime)?, before, "{operation}");
    }
    Ok(())
}

#[test]
fn a_failure_inside_the_handler_is_the_failure_of_the_operation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "IMPORT", Answer::Fail),
        Err(ObjectError::ControlError)
    );
    Ok(())
}

#[test]
fn a_failure_to_make_the_condition_is_the_failure_of_the_operation() -> Result<(), ObjectError> {
    const fn reject(_: &mut ThreadContext, _: &Runtime, _: LispError) -> Result<Word, ObjectError> {
        Err(ObjectError::Layout)
    }
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    runtime.register_lisp_error_converter(reject);
    assert_eq!(
        operate(&mut ctx, &runtime, "IMPORT", Answer::Continue),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn continuing_make_package_keeps_the_existing_package() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let made = operate(&mut ctx, &runtime, "MAKE-PACKAGE", Answer::Continue)?;
    assert_eq!(made, package(&ctx, &runtime, "CORRECT-TARGET")?.as_word());
    assert!(found(&mut ctx, &runtime, "CORRECT-TARGET", "FOO")?.is_some());
    Ok(())
}

#[test]
fn continuing_make_package_drops_only_the_taken_nickname() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let made = operate(
        &mut ctx,
        &runtime,
        "MAKE-PACKAGE-NICKNAME",
        Answer::Continue,
    )?;
    for name in ["CORRECT-NEW", "CORRECT-FREE"] {
        assert_eq!(package(&ctx, &runtime, name)?.as_word(), made, "{name}");
    }
    assert_ne!(package(&ctx, &runtime, "CORRECT-TARGET")?.as_word(), made);
    let nicknames = Package::from_word(made).nicknames(&ctx)?;
    assert_eq!(cdr(&ctx, nicknames)?, Word::NIL);
    Ok(())
}

#[test]
fn continuing_the_deletion_of_a_used_package_removes_it_from_its_users() -> Result<(), ObjectError>
{
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "DELETE-PACKAGE", Answer::Continue)?,
        Word::TRUE
    );
    assert_eq!(runtime.find_package(&ctx, "CORRECT-TARGET"), None);
    assert_eq!(
        package(&ctx, &runtime, "CORRECT-USER")?.use_list(&ctx)?,
        Word::NIL
    );
    Ok(())
}

#[test]
fn deleting_a_missing_package_is_correctable() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = string(&mut ctx, &runtime, "CORRECT-MISSING")?;
    assert_eq!(
        call(
            &mut ctx,
            &runtime,
            "DELETE-PACKAGE",
            &[name],
            Answer::Continue
        )?,
        Word::NIL
    );
    let name = string(&mut ctx, &runtime, "CORRECT-MISSING")?;
    assert_eq!(
        call(
            &mut ctx,
            &runtime,
            "DELETE-PACKAGE",
            &[name],
            Answer::Decline
        ),
        Err(ObjectError::PackageConflict)
    );
    let condition = ctx.take_pending_condition().ok_or(ObjectError::Layout)?;
    let datum = slot_ref(&ctx, Instance::from_word(condition), 0)?;
    assert_eq!(ncl_object::string_length(&ctx, datum)?, 15);
    Ok(())
}

#[test]
fn continuing_an_import_shadows_the_present_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    operate(&mut ctx, &runtime, "IMPORT", Answer::Continue)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "FOO")?.ok_or(ObjectError::Layout)?;
    assert_eq!(
        found(&mut ctx, &runtime, "CORRECT-TARGET", "FOO")?,
        Some((symbol.0, FindStatus::Internal))
    );
    let shadowing = package(&ctx, &runtime, "CORRECT-TARGET")?.shadowing_symbols(&ctx)?;
    assert_eq!(car(&ctx, shadowing)?, symbol.0);
    Ok(())
}

#[test]
fn continuing_an_export_imports_the_symbol_first() -> Result<(), ObjectError> {
    for (operation, name) in [("EXPORT", "BAR"), ("EXPORT-CONFLICT", "FOO")] {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        operate(&mut ctx, &runtime, operation, Answer::Continue)?;
        let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", name)?.ok_or(ObjectError::Layout)?;
        assert_eq!(
            found(&mut ctx, &runtime, "CORRECT-TARGET", name)?,
            Some((symbol.0, FindStatus::External)),
            "{operation}"
        );
    }
    Ok(())
}

#[test]
fn unexport_rejects_an_inaccessible_symbol_without_a_restart() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "BAR")?.ok_or(ObjectError::Layout)?;
    let target = string(&mut ctx, &runtime, "CORRECT-TARGET")?;
    assert_eq!(
        call(
            &mut ctx,
            &runtime,
            "UNEXPORT",
            &[symbol.0, target],
            Answer::Continue
        ),
        Err(ObjectError::PackageConflict)
    );
    Ok(())
}

#[test]
fn a_locked_package_is_neither_deleted_nor_shadow_imported_into() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    package(&ctx, &runtime, "CORRECT-TARGET")?.set_locked(&mut ctx, true)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "BAR")?
        .ok_or(ObjectError::Layout)?
        .0;
    for (operator, with_symbol) in [("DELETE-PACKAGE", false), ("SHADOWING-IMPORT", true)] {
        let target = string(&mut ctx, &runtime, "CORRECT-TARGET")?;
        let args = if with_symbol {
            vec![symbol, target]
        } else {
            vec![target]
        };
        assert_eq!(
            call(&mut ctx, &runtime, operator, &args, Answer::Continue),
            Err(ObjectError::TypeError),
            "{operator}"
        );
    }
    assert_eq!(found(&mut ctx, &runtime, "CORRECT-TARGET", "BAR")?, None);
    Ok(())
}

#[test]
fn malformed_designators_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "BAR")?
        .ok_or(ObjectError::Layout)?
        .0;
    let missing = string(&mut ctx, &runtime, "CORRECT-MISSING")?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "SHADOWING-IMPORT",
            &[symbol, missing],
            Answer::Decline
        )
        .is_err()
    );
    for improper in [true, false] {
        // The handler of the previous call may have collected, moving the symbol.
        let designators = if improper {
            let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "BAR")?
                .ok_or(ObjectError::Layout)?
                .0;
            make_cons(&mut ctx, &runtime, symbol, Word::fixnum(1))?
        } else {
            Word::fixnum(1)
        };
        let target = string(&mut ctx, &runtime, "CORRECT-TARGET")?;
        assert!(
            call(
                &mut ctx,
                &runtime,
                "SHADOWING-IMPORT",
                &[designators, target],
                Answer::Decline
            )
            .is_err()
        );
    }

    let nicknames = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    let name = string(&mut ctx, &runtime, "CORRECT-NEW")?;
    let key = string(&mut ctx, &runtime, "NICKNAMES")?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "MAKE-PACKAGE",
            &[name, key, nicknames],
            Answer::Decline
        )
        .is_err()
    );
    assert_eq!(runtime.find_package(&ctx, "CORRECT-NEW"), None);
    Ok(())
}

#[test]
fn deletion_reports_a_bad_designator_and_a_locked_user() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "DELETE-PACKAGE",
            &[Word::fixnum(1)],
            Answer::Decline
        )
        .is_err()
    );

    package(&ctx, &runtime, "CORRECT-USER")?.set_locked(&mut ctx, true)?;
    let target = string(&mut ctx, &runtime, "CORRECT-TARGET")?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "DELETE-PACKAGE",
            &[target],
            Answer::Continue
        )
        .is_err()
    );
    assert!(runtime.find_package(&ctx, "CORRECT-TARGET").is_some());
    Ok(())
}

#[test]
fn rejected_renames_and_definitions_leave_the_registry_alone() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    package(&ctx, &runtime, "CORRECT-TARGET")?.set_locked(&mut ctx, true)?;

    for (old, new) in [
        ("CORRECT-HOME", "CORRECT-USER"),
        ("CORRECT-TARGET", "CORRECT-RENAMED"),
        ("CORRECT-MISSING", "CORRECT-RENAMED"),
    ] {
        let old = string(&mut ctx, &runtime, old)?;
        let new = string(&mut ctx, &runtime, new)?;
        let result = call(
            &mut ctx,
            &runtime,
            "RENAME-PACKAGE",
            &[old, new],
            Answer::Decline,
        );
        assert!(result.is_err());
    }
    for nicknames in [None, Some(Word::fixnum(1))] {
        let old = string(&mut ctx, &runtime, "CORRECT-HOME")?;
        let new = string(&mut ctx, &runtime, "CORRECT-RENAMED")?;
        let nicknames = match nicknames {
            Some(nickname) => make_cons(&mut ctx, &runtime, nickname, Word::NIL)?,
            None => Word::fixnum(1),
        };
        let result = call(
            &mut ctx,
            &runtime,
            "RENAME-PACKAGE",
            &[old, new, nicknames],
            Answer::Decline,
        );
        assert!(result.is_err());
    }
    let old = string(&mut ctx, &runtime, "CORRECT-HOME")?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "RENAME-PACKAGE",
            &[old, Word::fixnum(1)],
            Answer::Decline
        )
        .is_err()
    );

    assert!(
        call(
            &mut ctx,
            &runtime,
            "MAKE-PACKAGE",
            &[Word::fixnum(1)],
            Answer::Decline
        )
        .is_err()
    );
    let used = string(&mut ctx, &runtime, "CORRECT-TARGET")?;
    let used = make_cons(&mut ctx, &runtime, used, Word::NIL)?;
    let name = string(&mut ctx, &runtime, "CORRECT-FRESH")?;
    let key = string(&mut ctx, &runtime, "USE")?;
    assert!(
        call(
            &mut ctx,
            &runtime,
            "MAKE-PACKAGE",
            &[name, key, used],
            Answer::Decline
        )
        .is_err()
    );

    assert!(runtime.find_package(&ctx, "CORRECT-HOME").is_some());
    assert_eq!(runtime.find_package(&ctx, "CORRECT-RENAMED"), None);
    Ok(())
}

#[test]
fn continuing_use_package_keeps_the_accessible_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-TARGET", "QUX")?.ok_or(ObjectError::Layout)?;
    let symbol = HeapRootedWord::new(&ctx, symbol.0)?;
    operate(&mut ctx, &runtime, "USE-PACKAGE", Answer::Continue)?;
    assert_kept(
        &mut ctx,
        &runtime,
        "CORRECT-TARGET",
        ("QUX", symbol.get()),
        FindStatus::External,
    )?;
    let used = package(&ctx, &runtime, "CORRECT-TARGET")?.use_list(&ctx)?;
    assert_eq!(
        car(&ctx, used)?,
        package(&ctx, &runtime, "CORRECT-HOME")?.as_word()
    );

    let settled = state(&mut ctx, &runtime)?;
    operate(&mut ctx, &runtime, "USE-PACKAGE", Answer::Decline)?;
    assert_eq!(state(&mut ctx, &runtime)?, settled);
    Ok(())
}

#[test]
fn continuing_an_export_keeps_the_symbol_that_a_user_sees() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let symbol = found(&mut ctx, &runtime, "CORRECT-USER", "BAZ")?.ok_or(ObjectError::Layout)?;
    let symbol = HeapRootedWord::new(&ctx, symbol.0)?;
    operate(&mut ctx, &runtime, "EXPORT-USER", Answer::Continue)?;
    assert_kept(
        &mut ctx,
        &runtime,
        "CORRECT-USER",
        ("BAZ", symbol.get()),
        FindStatus::Internal,
    )?;
    let status = found(&mut ctx, &runtime, "CORRECT-TARGET", "BAZ")?.map(|(_, status)| status);
    assert_eq!(status, Some(FindStatus::External));
    Ok(())
}

#[test]
fn failed_conflict_resolution_leaves_the_export_internal() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let target = found(&mut ctx, &runtime, "CORRECT-TARGET", "BAZ")?.ok_or(ObjectError::Layout)?;
    let target = HeapRootedWord::new(&ctx, target.0)?;
    let user = found(&mut ctx, &runtime, "CORRECT-USER", "BAZ")?.ok_or(ObjectError::Layout)?;
    let user = HeapRootedWord::new(&ctx, user.0)?;
    let shadows = package(&ctx, &runtime, "CORRECT-USER")?.shadowing_symbols(&ctx)?;
    let shadows = HeapRootedWord::new(&ctx, shadows)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "EXPORT-USER", Answer::ExhaustOnContinue),
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    assert_eq!(
        found(&mut ctx, &runtime, "CORRECT-TARGET", "BAZ")?,
        Some((target.get(), FindStatus::Internal))
    );
    assert_eq!(
        found(&mut ctx, &runtime, "CORRECT-USER", "BAZ")?,
        Some((user.get(), FindStatus::Internal))
    );
    assert_eq!(
        package(&ctx, &runtime, "CORRECT-USER")?.shadowing_symbols(&ctx)?,
        shadows.get()
    );
    Ok(())
}

#[test]
fn a_locked_user_stops_an_export_before_the_error_is_signaled() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    package(&ctx, &runtime, "CORRECT-USER")?.set_locked(&mut ctx, true)?;
    let before = state(&mut ctx, &runtime)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "EXPORT-USER", Answer::Transfer),
        Err(ObjectError::TypeError)
    );
    assert!(!ctx.take_non_local_exit());
    assert_eq!(state(&mut ctx, &runtime)?, before);
    Ok(())
}

#[test]
fn continuing_an_unintern_puts_an_inherited_symbol_in_place() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "UNINTERN", Answer::Continue)?,
        Word::TRUE
    );
    let symbol = found(&mut ctx, &runtime, "CORRECT-TWO", "ZOT")?.ok_or(ObjectError::Layout)?;
    assert_kept(
        &mut ctx,
        &runtime,
        "CORRECT-TARGET",
        ("ZOT", symbol.0),
        FindStatus::Internal,
    )
}

#[test]
fn continuing_make_package_keeps_the_symbol_of_the_first_used_package() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    let made = operate(&mut ctx, &runtime, "MAKE-PACKAGE-USE", Answer::Continue)?;
    assert_eq!(made, package(&ctx, &runtime, "CORRECT-NEW")?.as_word());
    assert_eq!(length(&ctx, Package::from_word(made).use_list(&ctx)?)?, 2);
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "QUX")?.ok_or(ObjectError::Layout)?;
    assert_kept(
        &mut ctx,
        &runtime,
        "CORRECT-NEW",
        ("QUX", symbol.0),
        FindStatus::Internal,
    )
}

/// Make `CORRECT-LATE` use the home and the target, which export different `QUX` symbols.
fn use_both(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    answer: Answer,
) -> Result<Word, ObjectError> {
    let used = pair(ctx, runtime, "CORRECT-HOME", "CORRECT-TARGET")?;
    let late = string(ctx, runtime, "CORRECT-LATE")?;
    call(ctx, runtime, "USE-PACKAGE", &[used, late], answer)
}

#[test]
fn use_package_checks_the_whole_list_before_using_any() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    runtime.ensure_package(&mut ctx, "CORRECT-LATE")?;
    assert_eq!(
        use_both(&mut ctx, &runtime, Answer::Transfer),
        Err(ObjectError::NonLocalExit)
    );
    assert!(ctx.take_non_local_exit());
    assert_eq!(
        package(&ctx, &runtime, "CORRECT-LATE")?.use_list(&ctx)?,
        Word::NIL
    );

    use_both(&mut ctx, &runtime, Answer::Continue)?;
    let used = package(&ctx, &runtime, "CORRECT-LATE")?.use_list(&ctx)?;
    assert_eq!(length(&ctx, used)?, 2);
    let symbol = found(&mut ctx, &runtime, "CORRECT-HOME", "QUX")?.ok_or(ObjectError::Layout)?;
    assert_kept(
        &mut ctx,
        &runtime,
        "CORRECT-LATE",
        ("QUX", symbol.0),
        FindStatus::Internal,
    )?;
    use_both(&mut ctx, &runtime, Answer::Decline)?;
    Ok(())
}

#[test]
fn a_shadowing_symbol_settles_the_conflict_between_used_packages() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    runtime.ensure_package(&mut ctx, "CORRECT-LATE")?;
    let name = string(&mut ctx, &runtime, "QUX")?;
    package(&ctx, &runtime, "CORRECT-LATE")?.shadow(&mut ctx, &runtime, name)?;
    use_both(&mut ctx, &runtime, Answer::Decline)?;
    let used = package(&ctx, &runtime, "CORRECT-LATE")?.use_list(&ctx)?;
    assert_eq!(length(&ctx, used)?, 2);
    Ok(())
}

#[test]
fn a_locked_used_package_stops_make_package_before_it_makes_one() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    populate(&mut ctx, &runtime)?;
    package(&ctx, &runtime, "CORRECT-HOME")?.set_locked(&mut ctx, true)?;
    assert_eq!(
        operate(&mut ctx, &runtime, "MAKE-PACKAGE-USE", Answer::Transfer),
        Err(ObjectError::TypeError)
    );
    assert!(!ctx.take_non_local_exit());
    assert_eq!(runtime.find_package(&ctx, "CORRECT-NEW"), None);
    Ok(())
}

/// Bounds the sweep; one operation allocates far less than this.
const ALLOCATION_LIMIT: usize = 1024;

#[test]
fn an_operation_that_runs_out_of_storage_can_be_repeated() -> Result<(), ObjectError> {
    for operation in OPERATIONS {
        let mut failures = 0;
        for count in 0..ALLOCATION_LIMIT {
            let (runtime, mut ctx) = start()?;
            populate(&mut ctx, &runtime)?;
            if operate(&mut ctx, &runtime, operation, Answer::Exhaust(count)).is_ok() {
                break;
            }
            failures += 1;
            ctx.take_pending_condition();
            state(&mut ctx, &runtime)?;
            let repeated = operate(&mut ctx, &runtime, operation, Answer::Continue);
            assert!(repeated.is_ok(), "{operation} {count}: {repeated:?}");
        }
        assert!((1..ALLOCATION_LIMIT).contains(&failures), "{operation}");
    }
    Ok(())
}

#[test]
fn a_package_locked_while_the_error_is_handled_is_not_changed() -> Result<(), ObjectError> {
    for (operation, locked) in [
        ("EXPORT-USER", "CORRECT-USER"),
        ("EXPORT-USER", "CORRECT-TARGET"),
        ("EXPORT", "CORRECT-TARGET"),
        ("IMPORT", "CORRECT-TARGET"),
        ("UNINTERN", "CORRECT-TARGET"),
        ("USE-PACKAGE", "CORRECT-TARGET"),
    ] {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        let before = state(&mut ctx, &runtime)?;
        let result = operate(&mut ctx, &runtime, operation, Answer::Lock(locked));
        assert!(result.is_err(), "{operation} {locked}");
        assert_eq!(state(&mut ctx, &runtime)?, before, "{operation} {locked}");
    }
    Ok(())
}

#[test]
fn a_locked_package_is_rejected_before_any_error_is_signaled() -> Result<(), ObjectError> {
    for operation in ["IMPORT", "EXPORT", "EXPORT-USER", "USE-PACKAGE", "UNINTERN"] {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        let before = state(&mut ctx, &runtime)?;
        package(&ctx, &runtime, "CORRECT-TARGET")?.set_locked(&mut ctx, true)?;
        let result = operate(&mut ctx, &runtime, operation, Answer::Transfer);
        assert!(result.is_err(), "{operation}");
        assert!(!ctx.take_non_local_exit(), "{operation}");
        assert_eq!(state(&mut ctx, &runtime)?, before, "{operation}");
    }
    Ok(())
}

#[test]
fn a_corrupted_package_is_rejected_before_any_error_is_signaled() -> Result<(), ObjectError> {
    for (operation, corrupted, slot) in [
        ("EXPORT", "CORRECT-TARGET", INTERNAL),
        ("EXPORT", "CORRECT-TARGET", EXTERNAL),
        ("EXPORT", "CORRECT-TARGET", USED_BY),
        ("EXPORT-USER", "CORRECT-USER", INTERNAL),
        ("EXPORT-USER", "CORRECT-USER", SHADOWING),
        ("USE-PACKAGE", "CORRECT-TARGET", INTERNAL),
        ("USE-PACKAGE", "CORRECT-TARGET", SHADOWING),
        ("USE-PACKAGE", "CORRECT-TARGET", USE_LIST),
        ("USE-PACKAGE", "CORRECT-HOME", EXTERNAL),
        ("MAKE-PACKAGE-USE", "CORRECT-HOME", EXTERNAL),
        ("MAKE-PACKAGE-USE", "CORRECT-TARGET", EXTERNAL),
        ("UNINTERN", "CORRECT-TARGET", SHADOWING),
        ("UNINTERN", "CORRECT-TARGET", USE_LIST),
        ("UNINTERN", "CORRECT-ONE", EXTERNAL),
        ("UNEXPORT", "CORRECT-TARGET", INTERNAL),
    ] {
        let (runtime, mut ctx) = start()?;
        populate(&mut ctx, &runtime)?;
        let object = package(&ctx, &runtime, corrupted)?.as_word();
        put(&mut ctx, object, slot, Word::fixnum(1))?;
        let result = operate(&mut ctx, &runtime, operation, Answer::Transfer);
        assert!(
            matches!(result, Err(ObjectError::TypeError | ObjectError::Layout)),
            "{operation} {corrupted} {slot}: {result:?}"
        );
        assert!(!ctx.take_non_local_exit(), "{operation} {corrupted} {slot}");
    }
    Ok(())
}
