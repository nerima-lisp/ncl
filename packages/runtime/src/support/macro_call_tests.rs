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

#[test]
fn expansion_boundary_consumes_an_exit_only_without_a_compiled_caller()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::ObjectError;
    let mut runtime = crate::Runtime::new()?;
    let mut leave_exit = |result: Result<u8, ObjectError>| {
        super::super::expansion_boundary(
            &mut runtime.context,
            |ctx| {
                ctx.set_non_local_exit(true);
                result
            },
            &ObjectError::NonLocalExit,
            || ObjectError::ControlError,
        )
    };
    assert_eq!(leave_exit(Ok(1)), Err(ObjectError::ControlError));
    assert_eq!(
        leave_exit(Err(ObjectError::TypeError)),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        leave_exit(Err(ObjectError::NonLocalExit)),
        Err(ObjectError::ControlError)
    );
    assert!(!runtime.context.take_non_local_exit());

    let thread = runtime.context.thread_access().as_non_null();
    let previous = ncl_sys::replace_native_context(thread, Some(std::ptr::NonNull::dangling()));
    let nested = super::super::expansion_boundary(
        &mut runtime.context,
        |ctx| {
            ctx.set_non_local_exit(true);
            Ok::<u8, ObjectError>(1)
        },
        &ObjectError::NonLocalExit,
        || ObjectError::ControlError,
    );
    let _ = ncl_sys::replace_native_context(thread, previous);
    assert_eq!(nested, Ok(1));
    assert!(runtime.context.take_non_local_exit());
    Ok(())
}
