//! Package predicates, the package-error reader, and rejected designator lists.

#![expect(clippy::unwrap_used, reason = "tests assert on package queries")]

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
fn package_error_package_reads_the_first_slot_and_packagep_tells_packages_apart() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register_package_builtins(&runtime).unwrap();
    let package = runtime.ensure_package(&mut ctx, "QUERIED").unwrap();
    let condition: Word = make_instance(&mut ctx, &runtime, Word::NIL, &[package])
        .unwrap()
        .into();
    let stored = call(
        &runtime,
        &mut ctx,
        "COMMON-LISP",
        "PACKAGE-ERROR-PACKAGE",
        &[condition],
    );
    let package = runtime.find_package(&mut ctx, "QUERIED").unwrap();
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
    register_package_builtins(&runtime).unwrap();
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
