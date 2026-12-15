//! Function name slot writes.
use ncl_object::{
    Function, ObjectError, Runtime, ThreadContext, Word, function_name, make_closure,
    make_code_object, make_simple_fun, set_function_name,
};

#[test]
fn function_name_writes_validate_function_layouts() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL)?;
    let simple = make_simple_fun(&mut ctx, &runtime, 1, Word::NIL, Word::NIL, code)?;
    let closure = make_closure(&mut ctx, &runtime, 1, Word::NIL, Word::NIL, code, &[])?;
    for function in [simple, closure] {
        set_function_name(&mut ctx, function, Word::TRUE)?;
        assert_eq!(function_name(&ctx, function)?, Word::TRUE);
    }
    assert!(matches!(
        set_function_name(&mut ctx, Function::from_word(Word::NIL), Word::TRUE),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}
