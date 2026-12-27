//! Package predicates, the package-error reader, and rejected designator lists.

#![expect(clippy::unwrap_used, reason = "tests assert on package queries")]

use ncl_conditions::{condition_class, make_condition};
use ncl_lib_packages::register as register_package_builtins;
use ncl_object::{
    FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_cons, make_instance,
};

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = runtime.function(ctx, package, name).unwrap();
    let function = FunctionObject::try_from(word).unwrap();
    runtime.call_builtin(ctx, function, args)
}

#[test]
fn package_error_package_reads_the_package_slot_and_packagep_tells_packages_apart() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    register_package_builtins(&runtime, &mut ctx).unwrap();
    let package = runtime.ensure_package(&mut ctx, "QUERIED").unwrap();
    let class = condition_class(&mut ctx, &runtime, "PACKAGE-ERROR").unwrap();
    let condition = make_condition(&mut ctx, &runtime, class, &[package]).unwrap();
    // An instance that is not a PACKAGE-ERROR must not hand out its first slot.
    let package = runtime.find_package(&ctx, "QUERIED").unwrap();
    let unrelated: Word = make_instance(&mut ctx, &runtime, Word::NIL, &[package])
        .unwrap()
        .into();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "COMMON-LISP",
            "PACKAGE-ERROR-PACKAGE",
            &[unrelated],
        ),
        Err(ObjectError::TypeError)
    );
    let stored = call(
        &runtime,
        &mut ctx,
        "COMMON-LISP",
        "PACKAGE-ERROR-PACKAGE",
        &[condition],
    );
    let package = runtime.find_package(&ctx, "QUERIED").unwrap();
    assert_eq!(stored, Ok(package));
    for (value, expected) in [(package, Word::TRUE), (Word::fixnum(1), Word::NIL)] {
        assert_eq!(
            call(&runtime, &mut ctx, "COMMON-LISP", "PACKAGEP", &[value]),
            Ok(expected)
        );
    }
}

#[test]
fn package_iterator_rejects_a_dotted_package_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register_package_builtins(&runtime, &mut ctx).unwrap();
    let dotted = make_cons(&mut ctx, &runtime, Word::NIL, Word::fixnum(1)).unwrap();
    assert!(
        call(
            &runtime,
            &mut ctx,
            "NCL-EXT",
            "%PACKAGE-ITERATOR-STATE",
            &[dotted, Word::NIL]
        )
        .is_err()
    );
}

#[test]
fn makunbound_and_remprop_change_only_what_they_name() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    register_package_builtins(&runtime, &mut ctx).unwrap();
    let package = runtime.ensure_package(&mut ctx, "PROPERTY-TESTS").unwrap();
    let (symbol, _) = ncl_object::Package::from_word(package)
        .intern(&mut ctx, &runtime, "PROPERTIES")
        .unwrap();
    ncl_object::set_symbol_value(&mut ctx, symbol, Word::fixnum(1)).unwrap();
    assert_eq!(
        call(&runtime, &mut ctx, "COMMON-LISP", "MAKUNBOUND", &[symbol]),
        Ok(symbol)
    );
    assert_eq!(ncl_object::symbol_value(&ctx, symbol), Ok(Word::UNBOUND));

    let mut plist = Word::NIL;
    for word in [4, 3, 2, 1] {
        plist = make_cons(&mut ctx, &runtime, Word::fixnum(word), plist).unwrap();
    }
    ncl_object::set_symbol_plist(&mut ctx, symbol, plist).unwrap();
    for (indicator, removed) in [(3, Word::TRUE), (7, Word::NIL), (1, Word::TRUE)] {
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                "COMMON-LISP",
                "REMPROP",
                &[symbol, Word::fixnum(indicator)],
            ),
            Ok(removed),
            "{indicator}"
        );
    }
    assert_eq!(ncl_object::symbol_plist(&ctx, symbol), Ok(Word::NIL));
}
