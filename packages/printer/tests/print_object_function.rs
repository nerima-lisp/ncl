//! `PRINT-OBJECT` and the default dispatch function called without the
//! arguments that their lambda lists require.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin results.")]

use ncl_object::{FunctionObject, Runtime, ThreadContext, Word};

#[test]
fn printing_functions_reject_missing_arguments() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    for (package, name) in [
        ("COMMON-LISP", "PRINT-OBJECT"),
        ("NCL-EXT", "%PPRINT-DEFAULT"),
    ] {
        for arguments in [&[][..], &[Word::fixnum(1)][..]] {
            let function = runtime.function(&mut ctx, package, name).unwrap();
            let function = FunctionObject::try_from(function).unwrap();
            let result = runtime.call_builtin(&mut ctx, function, arguments);
            assert!(result.is_err(), "{name} {}", arguments.len());
        }
    }
}
