//! `MACROEXPAND-1` refuses environment objects that are not environment entries.

#![expect(
    clippy::unwrap_used,
    reason = "Tests assert on builtin registration and fixtures."
)]

use ncl_lib_macros::{register, symbol};
use ncl_object::{FunctionObject, Runtime, ThreadContext, Word, make_cons};

#[test]
fn malformed_environments_are_refused() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register(&runtime, &mut ctx).unwrap();
    let expand = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "COMMON-LISP", "MACROEXPAND-1")
            .unwrap(),
    )
    .unwrap();
    let one = Word::fixnum(1);
    let name = symbol(&mut ctx, &runtime, "PLAIN-NAME").unwrap();
    let call = make_cons(&mut ctx, &runtime, name, Word::NIL).unwrap();

    let not_an_entry = make_cons(&mut ctx, &runtime, one, Word::NIL).unwrap();
    let entry = make_cons(&mut ctx, &runtime, one, one).unwrap();
    let without_name = make_cons(&mut ctx, &runtime, entry, Word::NIL).unwrap();

    for environment in [not_an_entry, without_name] {
        for form in [name, call] {
            let result = runtime.call_builtin(&mut ctx, expand, &[form, environment]);
            assert!(result.is_err(), "{form:?} in {environment:?}: {result:?}");
            let _ = ctx.take_pending_lisp_error();
        }
    }
}
