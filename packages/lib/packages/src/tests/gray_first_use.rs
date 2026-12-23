use super::*;
use ncl_object::{FindStatus, FunctionObject, LoadPort};

/// Stands in for the evaluator: exports `PROBE`, then moves every movable object.
#[derive(Debug)]
struct CollectingPort;

impl LoadPort for CollectingPort {
    fn load(
        &self,
        _: &mut ThreadContext,
        _: &Runtime,
        _: &BuiltinArgs<'_>,
        _: &mut MultipleValues,
    ) -> Result<Word, ObjectError> {
        Err(ObjectError::Layout)
    }

    fn load_gray_protocol(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<(), ObjectError> {
        let gray = runtime.ensure_package(ctx, "NCL-GRAY")?;
        ncl_object::with_heap_rooted_slice(ctx, &[gray], |ctx, gray| {
            let gray = gray.first().ok_or(ObjectError::Layout)?;
            Package::from_word(gray.get()).intern(ctx, runtime, "PROBE")?;
            let name = ncl_object::make_string(ctx, runtime, &['P', 'R', 'O', 'B', 'E'])?;
            Package::from_word(gray.get()).export(ctx, runtime, name)?;
            ctx.collect(true)
        })
    }
}

fn start() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    runtime.ensure_package(&mut ctx, "NCL-GRAY")?;
    runtime.ensure_package(&mut ctx, "GRAY-USER")?;
    runtime.set_load_port(Box::new(CollectingPort));
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_strict_forwarding(true);
    ctx.thread_access().set_conservative_scan_for_test(false);
    Ok((runtime, ctx))
}

fn text(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    ncl_object::make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, package, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, arguments)
}

fn status(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
) -> Result<Option<FindStatus>, ObjectError> {
    let package = runtime
        .find_package(ctx, package)
        .ok_or(ObjectError::Layout)?;
    Package::from_word(package)
        .find_symbol_by_name(ctx, "PROBE")
        .map(|found| found.map(|(_, status)| status))
}

#[test]
fn naming_the_package_does_not_evaluate_its_definitions() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = text(&mut ctx, &runtime, "NCL-GRAY")?;
    let package = call(&mut ctx, &runtime, "COMMON-LISP", "FIND-PACKAGE", &[name])?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "PACKAGE-NAME",
        &[package],
    )?;
    call(&mut ctx, &runtime, "COMMON-LISP", "LIST-ALL-PACKAGES", &[])?;
    let symbol = text(&mut ctx, &runtime, "PROBE")?;
    let user = text(&mut ctx, &runtime, "GRAY-USER")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "FIND-SYMBOL",
        &[symbol, user],
    )?;
    assert!(runtime.gray_protocol_unloaded());
    Ok(())
}

#[test]
fn symbol_lookups_see_the_exported_definitions() -> Result<(), ObjectError> {
    for operation in ["FIND-SYMBOL", "INTERN"] {
        let (runtime, mut ctx) = start()?;
        let symbol = text(&mut ctx, &runtime, "PROBE")?;
        let package = text(&mut ctx, &runtime, "NCL-GRAY")?;
        let found = call(
            &mut ctx,
            &runtime,
            "COMMON-LISP",
            operation,
            &[symbol, package],
        )?;
        assert!(!runtime.gray_protocol_unloaded(), "{operation}");
        let values = ctx.values().to_vec();
        let [primary, accessibility] = values.as_slice() else {
            return Err(ObjectError::Layout);
        };
        assert_eq!(*primary, found, "{operation}");
        assert_eq!(
            string_designator_text(&mut ctx, *accessibility)?,
            "EXTERNAL",
            "{operation}"
        );
    }
    Ok(())
}

#[test]
fn symbol_changes_keep_their_arguments_across_the_evaluation() -> Result<(), ObjectError> {
    for operation in ["IMPORT", "SHADOWING-IMPORT", "SHADOW", "UNINTERN"] {
        let (runtime, mut ctx) = start()?;
        let user = runtime
            .find_package(&ctx, "GRAY-USER")
            .ok_or(ObjectError::Layout)?;
        let (symbol, _) = Package::from_word(user).intern(&mut ctx, &runtime, "MOVED")?;
        let package = text(&mut ctx, &runtime, "NCL-GRAY")?;
        call(
            &mut ctx,
            &runtime,
            "COMMON-LISP",
            operation,
            &[symbol, package],
        )?;
        assert!(!runtime.gray_protocol_unloaded(), "{operation}");
        let gray = runtime
            .find_package(&ctx, "NCL-GRAY")
            .ok_or(ObjectError::Layout)?;
        let moved = Package::from_word(gray).find_symbol_by_name(&mut ctx, "MOVED")?;
        assert_eq!(moved.is_some(), operation != "UNINTERN", "{operation}");
        assert_eq!(
            status(&mut ctx, &runtime, "NCL-GRAY")?,
            Some(FindStatus::External),
            "{operation}"
        );
    }
    Ok(())
}

#[test]
fn using_the_package_inherits_the_definitions() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let used = text(&mut ctx, &runtime, "NCL-GRAY")?;
    let user = text(&mut ctx, &runtime, "GRAY-USER")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "USE-PACKAGE",
        &[used, user],
    )?;
    assert_eq!(
        status(&mut ctx, &runtime, "GRAY-USER")?,
        Some(FindStatus::Inherited)
    );
    Ok(())
}

#[test]
fn a_new_package_can_use_the_definitions() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let used = text(&mut ctx, &runtime, "NCL-GRAY")?;
    let used = ncl_object::make_cons(&mut ctx, &runtime, used, Word::NIL)?;
    let used = ncl_object::HeapRootedWord::new(&ctx, used)?;
    let keyword = text(&mut ctx, &runtime, "USE")?;
    let keyword = ncl_object::HeapRootedWord::new(&ctx, keyword)?;
    let name = text(&mut ctx, &runtime, "GRAY-CLIENT")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "MAKE-PACKAGE",
        &[name, keyword.get(), used.get()],
    )?;
    assert_eq!(
        status(&mut ctx, &runtime, "GRAY-CLIENT")?,
        Some(FindStatus::Inherited)
    );
    Ok(())
}

#[test]
fn symbol_searches_and_iterators_include_the_definitions() -> Result<(), ObjectError> {
    for (home, operation, words) in [
        ("COMMON-LISP", "FIND-ALL-SYMBOLS", &["PROBE"][..]),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATION-SYMBOLS",
            &["ALL", "GRAY-USER"][..],
        ),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATION-SYMBOLS",
            &["EXTERNAL", "NCL-GRAY"][..],
        ),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATOR-STATE",
            &["NCL-GRAY", "EXTERNAL"][..],
        ),
    ] {
        let (runtime, mut ctx) = start()?;
        let user = runtime
            .find_package(&ctx, "GRAY-USER")
            .ok_or(ObjectError::Layout)?;
        let user = ncl_object::HeapRootedWord::new(&ctx, user)?;
        let mut arguments = Vec::new();
        for word in words {
            let (symbol, _) = Package::from_word(user.get()).intern(&mut ctx, &runtime, word)?;
            arguments.push(symbol);
        }
        if operation == "%PACKAGE-ITERATOR-STATE" {
            let types = arguments.pop().ok_or(ObjectError::Layout)?;
            arguments.push(ncl_object::make_cons(&mut ctx, &runtime, types, Word::NIL)?);
        }
        let found = call(&mut ctx, &runtime, home, operation, &arguments)?;
        assert!(!runtime.gray_protocol_unloaded(), "{operation} {words:?}");
        assert_ne!(found, Word::NIL, "{operation} {words:?}");
    }
    Ok(())
}

#[test]
fn renaming_or_deleting_the_package_happens_after_the_evaluation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let package = text(&mut ctx, &runtime, "NCL-GRAY")?;
    let renamed = text(&mut ctx, &runtime, "OLD-GRAY")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "RENAME-PACKAGE",
        &[package, renamed],
    )?;
    assert_eq!(
        status(&mut ctx, &runtime, "OLD-GRAY")?,
        Some(FindStatus::External)
    );

    let (runtime, mut ctx) = start()?;
    let package = text(&mut ctx, &runtime, "NCL-GRAY")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "DELETE-PACKAGE",
        &[package],
    )?;
    assert!(!runtime.gray_protocol_unloaded());
    Ok(())
}
