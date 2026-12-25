//! `TYPEP` refuses type specifiers it cannot walk.

#![expect(
    clippy::unwrap_used,
    reason = "Tests assert on builtin registration and fixtures."
)]

use ncl_object::{FunctionObject, Package, Runtime, ThreadContext, Word, make_cons};

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Word {
    let package = runtime.find_package(ctx, "COMMON-LISP").unwrap();
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap()
        .0
}

#[test]
fn improper_and_value_type_specifiers_are_refused() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime).unwrap();
    let typep =
        FunctionObject::try_from(runtime.function(&mut ctx, "COMMON-LISP", "TYPEP").unwrap())
            .unwrap();
    let one = Word::fixnum(1);

    let mut specifiers = vec![symbol(&runtime, &mut ctx, "VALUES")];
    for operator in ["VALUES", "FUNCTION", "NOT", "AND", "OR"] {
        let operator = symbol(&runtime, &mut ctx, operator);
        specifiers.push(make_cons(&mut ctx, &runtime, operator, one).unwrap());
    }
    let and = symbol(&runtime, &mut ctx, "AND");
    let integer = symbol(&runtime, &mut ctx, "INTEGER");
    let improper = make_cons(&mut ctx, &runtime, integer, one).unwrap();
    specifiers.push(make_cons(&mut ctx, &runtime, and, improper).unwrap());

    for specifier in specifiers {
        let result = runtime.call_builtin(&mut ctx, typep, &[one, specifier]);
        assert!(result.is_err(), "{specifier:?}: {result:?}");
        let _ = ctx.take_pending_lisp_error();
    }
}
