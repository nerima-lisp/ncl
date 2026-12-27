//! `FUNCALL` and `APPLY` refuse a call that lacks their required arguments.

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

#[test]
fn a_call_without_a_function_or_an_argument_list_is_a_type_error() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_macros::register(&runtime, &mut ctx)?;

    for (name, arguments) in [
        ("FUNCALL", &[][..]),
        ("APPLY", &[][..]),
        ("APPLY", &[Word::NIL][..]),
    ] {
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction)?;
        let implementation = runtime
            .builtin_implementation(&ctx, FunctionObject::try_from(function)?)
            .ok_or(ObjectError::UndefinedFunction)?;
        let result = (implementation.function)(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(arguments),
            &mut MultipleValues::new(),
        );
        assert_eq!(result, Err(ObjectError::TypeError), "{name} {arguments:?}");
    }
    Ok(())
}
