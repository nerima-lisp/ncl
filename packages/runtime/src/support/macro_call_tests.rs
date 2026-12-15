#[test]
fn macro_call_rejects_a_closure_without_an_entry() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{FunctionObject, ObjectError, Word, make_closure, make_code_object};
    let mut runtime = crate::Runtime::new()?;
    let code = make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = make_closure(
        &mut runtime.context,
        &runtime.object,
        0,
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = FunctionObject::try_from(closure.as_word())?;
    assert_eq!(
        super::super::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            function,
            &[],
            &runtime.evaluator
        ),
        Err(ObjectError::Layout)
    );
    Ok(())
}
