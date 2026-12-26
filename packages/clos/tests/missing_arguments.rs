//! Calling a CLOS builtin implementation with too few arguments is refused.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

#[test]
fn a_missing_required_argument_is_a_type_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime).unwrap();

    for (name, required) in [
        ("%CLOS-DEFINE-CLASS", 3),
        ("CLASS-OF", 1),
        ("SLOT-EXISTS-P", 2),
        ("%CLOS-SET-INITFUNCTION", 1),
        ("%NO-NEXT-METHOD-DEFAULT", 2),
        ("%MAKE-LOAD-FORM-DEFAULT", 1),
        ("%MAKE-LOAD-FORM-CLASS", 1),
        ("%FUNCTION-KEYWORDS-DEFAULT", 1),
    ] {
        let function = ["COMMON-LISP", "NCL-EXT", "NCL-MOP"]
            .iter()
            .find_map(|package| runtime.function(&mut ctx, package, name))
            .unwrap();
        let function = FunctionObject::try_from(function).unwrap();
        let implementation = runtime.builtin_implementation(&ctx, function).unwrap();
        let arguments = [Word::NIL; 3];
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
