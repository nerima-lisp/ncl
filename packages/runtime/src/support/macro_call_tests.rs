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
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn macro_call_consumes_an_exit_only_without_a_compiled_caller()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{FunctionObject, ObjectError, Word, make_closure, make_code_object};
    #[cfg(target_arch = "x86_64")]
    let machine_code = [
        0xb8, 0x54, 0, 0, 0, // mov eax, (42 << 1)
        0xba, 1, 0, 0, 0,    // mov edx, 1
        0xc3, // ret
    ];
    #[cfg(target_arch = "aarch64")]
    let machine_code = [
        0x80, 0x0a, 0x80, 0xd2, // mov x0, #84
        0x21, 0x00, 0x80, 0xd2, // mov x1, #1
        0xc0, 0x03, 0x5f, 0xd6, // ret
    ];
    let mut runtime = crate::Runtime::new()?;
    let mut native =
        ncl_sys::alloc_code(machine_code.len()).map_err(|error| format!("{error:?}"))?;
    ncl_sys::write_code(&mut native, 0, &machine_code).map_err(|error| format!("{error:?}"))?;
    ncl_sys::publish_code(&mut native).map_err(|error| format!("{error:?}"))?;
    let code = make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        machine_code.len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = FunctionObject::try_from(closure.as_word())?;
    let mut call = |runtime: &mut crate::Runtime| {
        super::super::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            function,
            &[],
            &runtime.evaluator,
        )
    };

    runtime.context.set_non_local_exit(true);
    assert_eq!(call(&mut runtime), Err(ObjectError::ControlError));
    assert!(!runtime.context.take_non_local_exit());

    let thread = runtime.context.thread_access().as_non_null();
    let previous = ncl_sys::replace_native_context(thread, Some(std::ptr::NonNull::dangling()));
    runtime.context.set_non_local_exit(true);
    let nested = call(&mut runtime);
    let _ = ncl_sys::replace_native_context(thread, previous);
    assert_eq!(nested, Ok(Word::fixnum(42)));
    assert!(runtime.context.take_non_local_exit());
    Ok(())
}
