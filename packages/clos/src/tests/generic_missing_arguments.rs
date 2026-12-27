use super::*;

#[test]
fn expand_make_method_requires_a_form() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let function = runtime
        .function(&mut ctx, NCL_MOP, "%CLOS-EXPAND-MAKE-METHOD")
        .ok_or(ObjectError::Layout)?;
    let implementation = runtime
        .builtin_implementation(&ctx, FunctionObject::try_from(function)?)
        .ok_or(ObjectError::Layout)?;
    let result = (implementation.function)(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[]),
        &mut MultipleValues::new(),
    );
    assert_eq!(result, Err(ObjectError::TypeError));
    Ok(())
}
