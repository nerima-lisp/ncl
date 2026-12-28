use crate::{Runtime, RuntimeError};
use ncl_object::{LispError, ObjectError, Runtime as ObjectRuntime, ThreadContext, Word};

fn condition_converter_with_pending_object_error(
    context: &mut ThreadContext,
    _runtime: &ObjectRuntime,
    error: LispError,
) -> Result<Word, ObjectError> {
    context.set_pending(ObjectError::ControlError);
    match error {
        LispError::ProgramError(_) => Ok(Word::NIL),
        _ => Err(ObjectError::Layout),
    }
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn macro_call_rejects_and_clears_pending_native_error() -> Result<(), Box<dyn std::error::Error>> {
    let native = native_entry_code(ncl_sys::native_car as *const () as usize)?;
    let mut runtime = Runtime::new()?;
    let code = ncl_object::make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        native.as_slice().len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = ncl_object::make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = ncl_object::FunctionObject::try_from(closure.as_word())?;
    assert_eq!(
        crate::support::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            function,
            &[Word::NIL],
        ),
        Ok(Word::NIL),
    );
    assert_eq!(
        crate::support::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            function,
            &[Word::fixnum(1)],
        ),
        Err(ObjectError::Layout),
    );
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
fn successful_condition_conversion_reports_and_clears_pending_object_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    runtime
        .object
        .register_lisp_error_converter(condition_converter_with_pending_object_error);

    assert!(matches!(
        runtime.eval("(car)"),
        Err(RuntimeError::Object(ObjectError::ControlError))
    ));
    assert!(runtime.context.pending_is_none());
    assert!(!runtime.context.thread_access().runtime_error_pending());
    assert!(runtime.context.take_pending_condition().is_none());

    let value = runtime
        .eval("42")
        .unwrap_or_else(|error| panic!("follow-up evaluation: {error:?}"));
    assert_eq!(runtime.format_result(value), "42");
}

#[test]
fn condition_handler_invocation_outside_evaluation_is_rejected() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime.eval("42")?;
    assert_eq!(
        runtime.context.invoke_condition_handler(Word::NIL, &[]),
        Err(ObjectError::Layout),
    );
    Ok(())
}

#[test]
fn native_entry_propagates_an_object_error_left_by_a_condition_converter()
-> Result<(), RuntimeError> {
    fn convert(
        context: &mut ThreadContext,
        _: &ObjectRuntime,
        error: LispError,
    ) -> Result<Word, ObjectError> {
        context.set_pending(ObjectError::ControlError);
        match error {
            LispError::EndOfFile => Ok(Word::NIL),
            _ => Err(ObjectError::Layout),
        }
    }

    let mut runtime = Runtime::new()?;
    runtime.object.register_lisp_error_converter(convert);
    let result = runtime.evaluation().invoke_native(|thread| {
        let invocation = ncl_sys::with_native_context(
            thread,
            |invocation: &mut crate::support::NativeInvocation<'_>| {
                invocation
                    .context
                    .set_pending_lisp_error(LispError::EndOfFile);
            },
        );
        assert!(invocation.is_some());
        (Word::NIL.bits(), 0)
    });
    assert!(matches!(
        result,
        Err(RuntimeError::Object(ObjectError::ControlError))
    ));
    assert_eq!(runtime.context.take_pending_condition(), Some(Word::NIL));
    assert!(runtime.context.pending_is_none());
    Ok(())
}

#[test]
fn native_entry_preserves_an_undefined_function_condition() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    let condition = ncl_conditions::condition_from_lisp_error(
        &mut runtime.context,
        &runtime.object,
        LispError::CellError(ncl_object::CellError::UndefinedFunction { name: Word::NIL }),
    )?;
    let result = runtime.evaluation().invoke_native(|thread| {
        let invocation = ncl_sys::with_native_context(
            thread,
            |invocation: &mut crate::support::NativeInvocation<'_>| {
                invocation.context.set_pending_condition(condition);
                invocation
                    .context
                    .set_pending(ObjectError::UndefinedFunction);
            },
        );
        assert!(invocation.is_some());
        (Word::NIL.bits(), 0)
    });
    assert!(matches!(
        result,
        Err(RuntimeError::UndefinedFunction { .. })
    ));
    assert_eq!(
        runtime
            .access
            .evaluator
            .pending_undefined_function_condition(),
        Some(condition)
    );
    Ok(())
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn native_entry_code(address: usize) -> Result<ncl_sys::CodePtr, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "aarch64")]
    let bytes = {
        use ncl_asm_aarch64::{Assembler, Inst, Reg, RegOrSp};
        let mut assembler = Assembler::new();
        assembler.emit(&Inst::Mov {
            rd: RegOrSp::Reg(Reg(0)),
            rn: RegOrSp::Reg(Reg(21)),
        })?;
        for instruction in ncl_asm_aarch64::mov_imm64(Reg(9), u64::try_from(address)?) {
            assembler.emit(&instruction)?;
        }
        assembler.emit(&Inst::Br { rn: Reg(9) })?;
        assembler.finish()?.bytes
    };
    #[cfg(target_arch = "x86_64")]
    let bytes = {
        use ncl_asm_x86_64::{Assembler, Imm, Inst, Reg};
        let mut assembler = Assembler::new();
        for instruction in [
            Inst::MovRR(Reg::Rdi, Reg::R15),
            Inst::MovRI(Reg::R11, Imm::I64(i64::try_from(address)?)),
            Inst::JmpReg(Reg::R11),
        ] {
            assembler.emit(&instruction)?;
        }
        assembler.bytes().to_vec()
    };
    let mut native =
        ncl_sys::alloc_code(bytes.len()).map_err(|error| format!("alloc code: {error:?}"))?;
    ncl_sys::write_code(&mut native, 0, &bytes)
        .map_err(|error| format!("write code: {error:?}"))?;
    ncl_sys::publish_code(&mut native).map_err(|error| format!("publish code: {error:?}"))?;
    Ok(native)
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
#[repr(C)]
struct NativeResult {
    value: u64,
    count: u64,
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
extern "C" fn record_end_of_file(thread: std::ptr::NonNull<ncl_sys::Thread>) -> NativeResult {
    let _ = ncl_sys::with_native_context(
        thread,
        |invocation: &mut crate::support::NativeInvocation<'_>| {
            invocation
                .context
                .set_pending_lisp_error(LispError::EndOfFile);
        },
    );
    NativeResult {
        value: Word::NIL.bits(),
        count: 1,
    }
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
extern "C" fn record_undefined_function(
    thread: std::ptr::NonNull<ncl_sys::Thread>,
) -> NativeResult {
    let _ = ncl_sys::with_native_context(
        thread,
        |invocation: &mut crate::support::NativeInvocation<'_>| {
            let condition = ncl_conditions::condition_from_lisp_error(
                invocation.context,
                invocation.object,
                LispError::CellError(ncl_object::CellError::UndefinedFunction { name: Word::NIL }),
            );
            match condition {
                Ok(condition) => {
                    invocation.context.set_pending_condition(condition);
                    invocation
                        .context
                        .set_pending(ObjectError::UndefinedFunction);
                }
                Err(error) => invocation.context.set_pending(error),
            }
        },
    );
    NativeResult {
        value: Word::NIL.bits(),
        count: 1,
    }
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
extern "C" fn record_native_car_error(thread: std::ptr::NonNull<ncl_sys::Thread>) -> NativeResult {
    if let Ok(native) = native_entry_code(ncl_sys::native_car as *const () as usize) {
        let _ = ncl_sys::invoke_entry_with_function(
            &native,
            0,
            thread.as_ptr(),
            0,
            0,
            [Word::fixnum(7).bits(), 0, 0, 0],
            0,
        );
    } else {
        let _ = ncl_sys::with_native_context(
            thread,
            |invocation: &mut crate::support::NativeInvocation<'_>| {
                invocation.context.set_pending(ObjectError::Layout);
            },
        );
    }
    NativeResult {
        value: Word::NIL.bits(),
        count: 1,
    }
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn convert_native_error_with_pending_undefined_function(
    context: &mut ThreadContext,
    runtime: &ObjectRuntime,
    error: LispError,
) -> Result<Word, ObjectError> {
    if !matches!(error, LispError::TypeError { .. }) {
        return Err(ObjectError::Layout);
    }
    let condition = ncl_conditions::condition_from_lisp_error(
        context,
        runtime,
        LispError::CellError(ncl_object::CellError::UndefinedFunction { name: Word::NIL }),
    )?;
    let condition = ncl_object::HeapRootedWord::new(context, condition)?;
    let warning = ncl_conditions::make_typed_condition(
        context,
        runtime,
        ncl_conditions::ConditionIdentifier::Warning,
        &[],
    )
    .map_err(|_| ObjectError::Layout)?;
    context.set_pending_condition(condition.get());
    context.set_pending(ObjectError::UndefinedFunction);
    Ok(warning.as_word())
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn convert_end_of_file_with_object_error(
    context: &mut ThreadContext,
    _: &ObjectRuntime,
    error: LispError,
) -> Result<Word, ObjectError> {
    if !matches!(error, LispError::EndOfFile) {
        return Err(ObjectError::Layout);
    }
    context.set_pending(ObjectError::ControlError);
    Ok(Word::NIL)
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn pending_error_entry(
    runtime: &mut Runtime,
    address: usize,
) -> Result<(ncl_sys::CodePtr, ncl_object::HeapRootedWord), Box<dyn std::error::Error>> {
    let native = native_entry_code(address)?;
    let code = ncl_object::make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        native.as_slice().len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = ncl_object::make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = ncl_object::HeapRootedWord::new(&runtime.context, closure.as_word())?;
    Ok((native, function))
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn compiled_entry_returns_object_error_from_converter() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let (native, function) =
        pending_error_entry(&mut runtime, record_end_of_file as *const () as usize)?;
    runtime
        .object
        .register_lisp_error_converter(convert_end_of_file_with_object_error);
    assert!(matches!(
        runtime
            .evaluation()
            .invoke_compiled(native.address(), function.get()),
        Err(RuntimeError::Object(ObjectError::ControlError))
    ));
    assert_eq!(runtime.context.take_pending_condition(), Some(Word::NIL));
    assert!(runtime.context.pending_is_none());
    Ok(())
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn compiled_entry_retains_undefined_function_condition() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let (native, function) = pending_error_entry(
        &mut runtime,
        record_undefined_function as *const () as usize,
    )?;
    assert!(matches!(
        runtime
            .evaluation()
            .invoke_compiled(native.address(), function.get()),
        Err(RuntimeError::UndefinedFunction { .. })
    ));
    assert!(
        runtime
            .access
            .evaluator
            .pending_undefined_function_condition()
            .is_some()
    );
    assert!(runtime.context.pending_is_none());
    Ok(())
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn compiled_native_error_preserves_undefined_function_from_converter()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let (native, function) =
        pending_error_entry(&mut runtime, record_native_car_error as *const () as usize)?;
    runtime
        .object
        .register_lisp_error_converter(convert_native_error_with_pending_undefined_function);
    assert!(matches!(
        runtime
            .evaluation()
            .invoke_compiled(native.address(), function.get()),
        Err(RuntimeError::UndefinedFunction { .. })
    ));
    assert!(
        runtime
            .access
            .evaluator
            .pending_undefined_function_condition()
            .is_some()
    );
    assert!(runtime.context.pending_is_none());
    Ok(())
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn function_caller_returns_object_error_from_converter() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, MultipleValues,
        typed::FunctionDesignator,
    };

    let mut runtime = Runtime::new()?;
    let (_native, function) =
        pending_error_entry(&mut runtime, record_end_of_file as *const () as usize)?;
    runtime
        .object
        .register_lisp_error_converter(convert_end_of_file_with_object_error);
    let mut values = MultipleValues::new();
    let result = crate::RuntimeFunctionCaller.call_function(
        &mut runtime.context,
        &runtime.object,
        FunctionDesignator::Function(FunctionObject::try_from(function.get())?),
        FunctionArguments::new(&[]),
        &mut values,
    );
    assert_eq!(result, Err(ObjectError::ControlError));
    assert_eq!(runtime.context.take_pending_condition(), Some(Word::NIL));
    assert!(runtime.context.pending_is_none());
    Ok(())
}

#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
extern "C" fn record_error(thread: std::ptr::NonNull<ncl_sys::Thread>, _: Word) -> Word {
    let _ = ncl_sys::with_native_context(
        thread,
        |invocation: &mut crate::support::NativeInvocation<'_>| {
            invocation
                .context
                .set_pending_lisp_error(LispError::EndOfFile);
        },
    );
    Word::NIL
}

#[test]
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
fn compiled_entry_propagates_converter_failure() -> Result<(), Box<dyn std::error::Error>> {
    fn fail_conversion(
        _: &mut ThreadContext,
        _: &ObjectRuntime,
        error: LispError,
    ) -> Result<Word, ObjectError> {
        if matches!(error, LispError::EndOfFile) {
            Err(ObjectError::Layout)
        } else {
            Ok(Word::NIL)
        }
    }
    fn convert_with_native_error(
        context: &mut ThreadContext,
        _: &ObjectRuntime,
        error: LispError,
    ) -> Result<Word, ObjectError> {
        if !matches!(error, LispError::EndOfFile) {
            return Err(ObjectError::Layout);
        }
        let native = native_entry_code(ncl_sys::native_car as *const () as usize)
            .map_err(|_| ObjectError::Layout)?;
        let thread = context.thread_access().as_non_null();
        let _ = ncl_sys::invoke_entry_with_function(
            &native,
            0,
            thread.as_ptr(),
            0,
            0,
            [Word::fixnum(1).bits(), 0, 0, 0],
            0,
        );
        Ok(Word::NIL)
    }
    let native = native_entry_code(record_error as *const () as usize)?;
    let mut runtime = Runtime::new()?;
    let code = ncl_object::make_code_object(
        &mut runtime.context,
        &runtime.object,
        0,
        native.as_slice().len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let function = ncl_object::make_closure(
        &mut runtime.context,
        &runtime.object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = ncl_object::HeapRootedWord::new(&runtime.context, function.as_word())?;
    runtime
        .object
        .register_lisp_error_converter(fail_conversion);
    assert_eq!(
        crate::support::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            ncl_object::FunctionObject::try_from(function.get())?,
            &[],
        ),
        Err(ObjectError::Layout),
    );
    assert!(!runtime.context.thread_access().runtime_error_pending());
    assert!(matches!(
        runtime
            .evaluation()
            .invoke_compiled(native.address(), function.get()),
        Err(RuntimeError::Object(ObjectError::Layout))
    ));
    assert!(!runtime.context.thread_access().runtime_error_pending());
    runtime
        .object
        .register_lisp_error_converter(convert_with_native_error);
    assert!(matches!(
        runtime
            .evaluation()
            .invoke_compiled(native.address(), function.get()),
        Err(RuntimeError::NativeFailure {
            error: ncl_sys::NativeError::TypeMismatch { .. },
            ..
        })
    ));
    assert!(!runtime.context.thread_access().runtime_error_pending());
    assert_eq!(
        crate::support::call_macro_function(
            &mut runtime.context,
            &runtime.object,
            ncl_object::FunctionObject::try_from(function.get())?,
            &[],
        ),
        Err(ObjectError::Layout),
    );
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}
