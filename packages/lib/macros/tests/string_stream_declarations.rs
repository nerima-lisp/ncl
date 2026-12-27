//! Failures while the string stream macros look for the declarations of a body.

use ncl_lib_macros::{list, register, symbol};
use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_string};

#[test]
fn an_unreadable_body_form_is_an_error() -> Result<(), ObjectError> {
    let foreign_runtime = Runtime::new()?;
    let mut foreign_ctx = ThreadContext::new();
    foreign_ctx.register(&foreign_runtime)?;
    let foreign_form = list(&mut foreign_ctx, &foreign_runtime, &[Word::fixnum(7)])?;

    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let variable = symbol(&mut ctx, &runtime, "S")?;
    let text = make_string(&mut ctx, &runtime, &['a'])?;
    let input = list(&mut ctx, &runtime, &[variable, text])?;
    let output = list(&mut ctx, &runtime, &[variable])?;

    // The body cons passes the tag check but cannot be read from this runtime's heap.
    for (name, specification) in [
        ("WITH-INPUT-FROM-STRING", input),
        ("WITH-OUTPUT-TO-STRING", output),
    ] {
        let operator = symbol(&mut ctx, &runtime, name)?;
        let form = list(&mut ctx, &runtime, &[operator, specification, foreign_form])?;
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction)?;
        let function = FunctionObject::try_from(function)?;
        assert!(matches!(
            runtime.call_builtin(&mut ctx, function, &[form, Word::NIL]),
            Err(ObjectError::Storage(_))
        ));
    }
    Ok(())
}
