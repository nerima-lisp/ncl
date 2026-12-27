use super::*;
use ncl_object::{FindStatus, FunctionObject, HeapRootedWord, LoadPort};
use std::sync::atomic::{AtomicBool, Ordering};

/// Stands in for the evaluator: exports `PROBE`, then moves every movable object.
#[derive(Debug, Default)]
struct CollectingPort {
    fail_next: AtomicBool,
}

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
        if self.fail_next.swap(false, Ordering::Relaxed) {
            return Err(ObjectError::ControlError);
        }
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
    start_with(CollectingPort::default())
}

fn start_with(port: CollectingPort) -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    runtime.ensure_package(&mut ctx, "NCL-GRAY")?;
    runtime.ensure_package(&mut ctx, "GRAY-USER")?;
    runtime.set_load_port(Box::new(port));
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
    let client = text(&mut ctx, &runtime, "GRAY-USER")?;
    call(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "USE-PACKAGE",
        &[used, client],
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

#[derive(Clone, Copy, Debug)]
enum Argument {
    Nil,
    Text(&'static str),
    Symbol(&'static str),
    TextList(&'static str),
    SymbolList(&'static str),
    DottedList(&'static str),
    Number,
    NumberList,
    Package(&'static str),
}

fn argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Argument,
) -> Result<Word, ObjectError> {
    let user = |ctx: &mut ThreadContext, name: &str| {
        let user = runtime
            .find_package(ctx, "GRAY-USER")
            .ok_or(ObjectError::Layout)?;
        Package::from_word(user)
            .intern(ctx, runtime, name)
            .map(|(symbol, _)| symbol)
    };
    let (element, tail) = match argument {
        Argument::Nil => return Ok(Word::NIL),
        Argument::Number => return Ok(Word::fixnum(1)),
        Argument::Text(value) => return text(ctx, runtime, value),
        Argument::Symbol(name) => return user(ctx, name),
        Argument::Package(name) => {
            return runtime.find_package(ctx, name).ok_or(ObjectError::Layout);
        }
        Argument::TextList(value) => (text(ctx, runtime, value)?, Word::NIL),
        Argument::SymbolList(name) => (user(ctx, name)?, Word::NIL),
        Argument::DottedList(value) => (text(ctx, runtime, value)?, Word::fixnum(1)),
        Argument::NumberList => (Word::fixnum(1), Word::NIL),
    };
    ncl_object::make_cons(ctx, runtime, element, tail)
}

fn apply(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    home: &str,
    operation: &str,
    arguments: &[Argument],
) -> Result<Word, ObjectError> {
    let mut roots = Vec::new();
    for value in arguments {
        let word = argument(ctx, runtime, *value)?;
        roots.push(HeapRootedWord::new(ctx, word)?);
    }
    let words = roots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    call(ctx, runtime, home, operation, &words)
}

#[test]
fn a_failed_evaluation_fails_the_operation_and_the_next_call_tries_again() -> Result<(), ObjectError>
{
    use Argument::{Nil, Package, Symbol, SymbolList, Text, TextList};
    for (home, operation, arguments) in [
        (
            "COMMON-LISP",
            "FIND-SYMBOL",
            &[Text("PROBE"), Text("NCL-GRAY")][..],
        ),
        (
            "COMMON-LISP",
            "INTERN",
            &[Text("PROBE"), Text("NCL-GRAY")][..],
        ),
        (
            "COMMON-LISP",
            "FIND-SYMBOL",
            &[Symbol("PROBE"), Text("NCL-GRAY")][..],
        ),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("NCL-GRAY"), Symbol("OLD-GRAY")][..],
        ),
        ("COMMON-LISP", "EXPORT", &[Nil, Text("NCL-GRAY")][..]),
        ("COMMON-LISP", "UNEXPORT", &[Nil, Text("NCL-GRAY")][..]),
        ("COMMON-LISP", "IMPORT", &[Nil, Text("NCL-GRAY")][..]),
        (
            "COMMON-LISP",
            "SHADOWING-IMPORT",
            &[Nil, Text("NCL-GRAY")][..],
        ),
        ("COMMON-LISP", "SHADOW", &[Nil, Text("NCL-GRAY")][..]),
        (
            "COMMON-LISP",
            "UNINTERN",
            &[Symbol("MOVED"), Text("NCL-GRAY")][..],
        ),
        ("COMMON-LISP", "USE-PACKAGE", &[Nil, Text("NCL-GRAY")][..]),
        (
            "COMMON-LISP",
            "USE-PACKAGE",
            &[Text("NCL-GRAY"), Text("GRAY-USER")][..],
        ),
        (
            "COMMON-LISP",
            "MAKE-PACKAGE",
            &[Text("GRAY-CLIENT"), Text("USE"), TextList("NCL-GRAY")][..],
        ),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("NCL-GRAY"), Text("OLD-GRAY")][..],
        ),
        ("COMMON-LISP", "DELETE-PACKAGE", &[Text("NCL-GRAY")][..]),
        ("COMMON-LISP", "FIND-ALL-SYMBOLS", &[Text("PROBE")][..]),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATION-SYMBOLS",
            &[Symbol("ALL"), Symbol("GRAY-USER")][..],
        ),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATION-SYMBOLS",
            &[Symbol("EXTERNAL"), Symbol("NCL-GRAY")][..],
        ),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATOR-STATE",
            &[Symbol("NCL-GRAY"), SymbolList("EXTERNAL")][..],
        ),
        ("NCL-EXT", "LOCK-PACKAGE", &[Package("NCL-GRAY")][..]),
    ] {
        let (runtime, mut ctx) = start_with(CollectingPort {
            fail_next: AtomicBool::new(true),
        })?;
        crate::register(&runtime, &mut ctx)?;

        assert_eq!(
            apply(&mut ctx, &runtime, home, operation, arguments),
            Err(ObjectError::ControlError),
            "{operation} {arguments:?}"
        );
        assert!(runtime.gray_protocol_unloaded(), "{operation}");
        apply(&mut ctx, &runtime, home, operation, arguments)?;
        assert!(!runtime.gray_protocol_unloaded(), "{operation}");
    }
    Ok(())
}

#[test]
fn rejected_arguments_leave_the_definitions_unloaded() -> Result<(), ObjectError> {
    use Argument::{DottedList, Nil, Number, NumberList, SymbolList, Text};
    for (home, operation, arguments) in [
        (
            "COMMON-LISP",
            "USE-PACKAGE",
            &[DottedList("NCL-GRAY"), Text("GRAY-USER")][..],
        ),
        (
            "COMMON-LISP",
            "MAKE-PACKAGE",
            &[Text("GRAY-CLIENT"), Text("USE"), DottedList("NCL-GRAY")][..],
        ),
        (
            "NCL-EXT",
            "%PACKAGE-ITERATOR-STATE",
            &[DottedList("NCL-GRAY"), SymbolList("EXTERNAL")][..],
        ),
        (
            "COMMON-LISP",
            "USE-PACKAGE",
            &[NumberList, Text("GRAY-USER")][..],
        ),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("GRAY-USER"), Number][..],
        ),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("GRAY-USER"), Text("OTHER"), DottedList("ALIAS")][..],
        ),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("GRAY-USER"), Text("OTHER"), NumberList][..],
        ),
        (
            "COMMON-LISP",
            "SHADOWING-IMPORT",
            &[DottedList("CAR"), Text("GRAY-USER")][..],
        ),
        ("COMMON-LISP", "MAKE-PACKAGE", &[Number][..]),
        (
            "COMMON-LISP",
            "RENAME-PACKAGE",
            &[Text("GRAY-USER"), Text("COMMON-LISP")][..],
        ),
        (
            "COMMON-LISP",
            "MAKE-PACKAGE",
            &[Text("OTHER"), Number, Nil][..],
        ),
        ("NCL-EXT", "LOCK-PACKAGE", &[Nil][..]),
        ("NCL-EXT", "UNLOCK-PACKAGE", &[Nil][..]),
        ("NCL-EXT", "PACKAGE-LOCKED-P", &[Nil][..]),
    ] {
        let (runtime, mut ctx) = start()?;
        crate::register(&runtime, &mut ctx)?;

        assert!(
            apply(&mut ctx, &runtime, home, operation, arguments).is_err(),
            "{operation} {arguments:?}"
        );
        assert!(runtime.gray_protocol_unloaded(), "{operation}");
    }
    Ok(())
}

#[test]
fn deleting_a_deleted_package_returns_nil() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let package = argument(&mut ctx, &runtime, Argument::Package("GRAY-USER"))?;
    let package = HeapRootedWord::new(&ctx, package)?;
    for expected in [Word::TRUE, Word::NIL] {
        assert_eq!(
            call(
                &mut ctx,
                &runtime,
                "COMMON-LISP",
                "DELETE-PACKAGE",
                &[package.get()],
            )?,
            expected
        );
    }
    assert!(runtime.gray_protocol_unloaded());
    Ok(())
}

#[test]
fn a_locked_package_rejects_a_shadowing_import() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    crate::register(&runtime, &mut ctx)?;
    apply(
        &mut ctx,
        &runtime,
        "NCL-EXT",
        "LOCK-PACKAGE",
        &[Argument::Package("GRAY-USER")],
    )?;
    let common = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let (symbol, _) = Package::from_word(common).intern(&mut ctx, &runtime, "CAR")?;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let package = text(&mut ctx, &runtime, "GRAY-USER")?;

    assert!(
        call(
            &mut ctx,
            &runtime,
            "COMMON-LISP",
            "SHADOWING-IMPORT",
            &[symbol.get(), package],
        )
        .is_err()
    );
    assert!(runtime.gray_protocol_unloaded());
    Ok(())
}
