//! `PACKAGE-ERROR`s that offer a `CONTINUE` restart, and what continuing does.

use ncl_conditions::{condition_class, invoke_restart_by_name, pop_handler, push_handler};
use ncl_object::{
    FindStatus, FunctionObject, HeapRootedWord, Instance, LispError, ObjectError, Package, Runtime,
    ThreadContext, Word, car, cdr, make_cons, make_string, slot_ref,
};
use ncl_packages::PackageListOperations;
use std::ptr::NonNull;

/// What the handler does with the condition.
#[derive(Clone, Copy, Debug)]
enum Answer {
    Continue,
    Transfer,
    Decline,
    Fail,
}

/// Act on the answer that the handler word encodes, then collect.
fn respond(
    _: NonNull<()>,
    ctx: &mut ThreadContext,
    handler: Word,
    _: &[Word],
) -> Result<Word, ObjectError> {
    if handler == Word::fixnum(1) {
        ctx.set_non_local_exit(true);
    } else if handler == Word::fixnum(2) {
        return Err(ObjectError::ControlError);
    } else if handler != Word::NIL {
        let marker =
            invoke_restart_by_name(ctx, handler, &[]).map_err(|_| ObjectError::ControlError)?;
        ctx.set_values(&[marker]);
    }
    ctx.collect(true)?;
    Ok(Word::NIL)
}

fn start() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime)?;
    ncl_lib_packages::register(&runtime)?;
    ctx.set_evaluator_runtime(NonNull::<()>::dangling().as_ptr());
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
        Answer::Continue => string(ctx, runtime, "CONTINUE")?,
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
    let result = runtime.call_builtin(ctx, FunctionObject::try_from(function)?, &args);
    pop_handler(ctx, runtime, chain);
    result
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

/// `CORRECT-HOME::FOO`, a different `CORRECT-TARGET::FOO`, and `CORRECT-USER` using the target.
fn populate(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for name in ["CORRECT-HOME", "CORRECT-TARGET", "CORRECT-USER"] {
        runtime.ensure_package(ctx, name)?;
    }
    for name in ["CORRECT-HOME", "CORRECT-TARGET"] {
        package(ctx, runtime, name)?.intern(ctx, runtime, "FOO")?;
    }
    package(ctx, runtime, "CORRECT-HOME")?.intern(ctx, runtime, "BAR")?;
    let target = package(ctx, runtime, "CORRECT-TARGET")?.as_word();
    package(ctx, runtime, "CORRECT-USER")?.use_package(ctx, runtime, target)?;
    Ok(())
}

/// The calls that signal a correctable error about `CORRECT-TARGET` after [`populate`].
const OPERATIONS: [&str; 6] = [
    "MAKE-PACKAGE",
    "MAKE-PACKAGE-NICKNAME",
    "DELETE-PACKAGE",
    "IMPORT",
    "EXPORT",
    "EXPORT-CONFLICT",
];

fn operate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operation: &str,
    answer: Answer,
) -> Result<Word, ObjectError> {
    let target = string(ctx, runtime, "CORRECT-TARGET")?;
    if operation == "MAKE-PACKAGE-NICKNAME" {
        let free = string(ctx, runtime, "CORRECT-FREE")?;
        let nicknames = make_cons(ctx, runtime, free, Word::NIL)?;
        let nicknames = make_cons(ctx, runtime, target, nicknames)?;
        let name = string(ctx, runtime, "CORRECT-NEW")?;
        let key = string(ctx, runtime, "NICKNAMES")?;
        return call(
            ctx,
            runtime,
            "MAKE-PACKAGE",
            &[name, key, nicknames],
            answer,
        );
    }
    let symbol = match operation {
        "IMPORT" | "EXPORT-CONFLICT" => Some("FOO"),
        "EXPORT" => Some("BAR"),
        _ => None,
    };
    let Some(symbol) = symbol else {
        return call(ctx, runtime, operation, &[target], answer);
    };
    let symbol = found(ctx, runtime, "CORRECT-HOME", symbol)?
        .ok_or(ObjectError::Layout)?
        .0;
    let operator = operation.strip_suffix("-CONFLICT").unwrap_or(operation);
    call(ctx, runtime, operator, &[symbol, target], answer)
}

/// The observable state that a rejected operation must leave alone.
fn state(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(bool, bool, Vec<Option<FindStatus>>), ObjectError> {
    let user = package(ctx, runtime, "CORRECT-USER")?.use_list(ctx)?;
    let mut statuses = Vec::new();
    for name in ["FOO", "BAR"] {
        statuses.push(found(ctx, runtime, "CORRECT-TARGET", name)?.map(|(_, status)| status));
    }
    Ok((
        user != Word::NIL,
        runtime.find_package(ctx, "CORRECT-NEW").is_some(),
        statuses,
    ))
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
