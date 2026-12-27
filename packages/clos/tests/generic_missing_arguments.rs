//! Required arguments of generic-function builtins.

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

#[test]
fn missing_required_arguments_are_rejected() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    for (name, required) in [
        ("%MAKE-INSTANCE-DEFAULT", 1),
        ("%INITIALIZE-INSTANCE-DEFAULT", 1),
        ("%SHARED-INITIALIZE-DEFAULT", 2),
        ("%CHANGE-CLASS-DEFAULT", 2),
        ("%UPDATE-DIFFERENT-CLASS-DEFAULT", 2),
        ("%UPDATE-INSTANCE-FOR-REDEFINED-CLASS-DEFAULT", 4),
        ("%ALLOCATE-INSTANCE-DEFAULT", 1),
        ("%MAKE-INSTANCES-OBSOLETE-DEFAULT", 1),
        ("%ADD-METHOD-DEFAULT", 2),
        ("%REMOVE-METHOD-DEFAULT", 2),
        ("%COMPUTE-APPLICABLE-METHODS-DEFAULT", 2),
        ("%CLOS-ADD-METHOD", 3),
        ("%CLOS-DISPATCH", 2),
        ("%CLOS-DEFINE-GENERIC", 2),
        ("%CLOS-REDEFINE-GENERIC", 2),
        ("%CLOS-GENERIC-FUNCTION-REGISTERED-P", 1),
        ("%CLOS-INVOKE-METHOD", 3),
        ("%CLOS-EXPAND-CALL-METHOD", 2),
        ("MAKE-INSTANCE", 1),
        ("FIND-METHOD", 1),
    ] {
        let function = ["COMMON-LISP", "NCL-EXT", "NCL-MOP"]
            .iter()
            .find_map(|package| runtime.function(&mut ctx, package, name))
            .ok_or(ObjectError::Layout)?;
        let implementation = runtime
            .builtin_implementation(&ctx, FunctionObject::try_from(function)?)
            .ok_or(ObjectError::Layout)?;
        let arguments = [Word::NIL; 4];
        for supplied in 0..required {
            let result = (implementation.function)(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&arguments[..supplied]),
                &mut MultipleValues::new(),
            );
            assert!(
                matches!(result, Err(ObjectError::TypeError)),
                "{name} with {supplied} arguments returned {result:?}"
            );
        }
    }
    Ok(())
}
