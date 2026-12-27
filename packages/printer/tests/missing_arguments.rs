//! Calling a printer builtin implementation with too few arguments is refused.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

#[test]
fn a_missing_required_argument_is_a_type_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_printer::register(&mut ctx, &runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();

    for (package, name, required) in [
        ("COMMON-LISP", "PRINC", 1),
        ("COMMON-LISP", "PRIN1", 1),
        ("COMMON-LISP", "PRINT", 1),
        ("COMMON-LISP", "PRINT-OBJECT", 2),
        ("NCL-EXT", "%PPRINT-DEFAULT", 2),
    ] {
        let function = runtime.function(&mut ctx, package, name).unwrap();
        let function = FunctionObject::try_from(function).unwrap();
        let implementation = runtime.builtin_implementation(&ctx, function).unwrap();
        let arguments = [Word::NIL; 2];
        for supplied in 0..required {
            let result = (implementation.function)(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(arguments.get(..supplied).unwrap()),
                &mut MultipleValues::new(),
            );
            assert!(
                matches!(result, Err(ObjectError::TypeError)),
                "{name} with {supplied} arguments returned {result:?}"
            );
        }
    }
}
