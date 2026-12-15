use std::collections::BTreeMap;

use ncl_codegen::{ConstantName, RuntimeAbi, TYPE_ERROR_EXPECTED_LIST};

use super::NativeAbi;

#[test]
fn list_type_constant_uses_the_function_constant_index() -> Result<(), ncl_object::ObjectError> {
    let object = ncl_object::Runtime::new()?;
    let functions = BTreeMap::new();
    let abi = NativeAbi {
        object: &object,
        functions: &functions,
        undefined_function_stub: 0,
        type_error_list_constant_index: Some(7),
    };
    assert_eq!(
        abi.constant_word_named(ConstantName::new(TYPE_ERROR_EXPECTED_LIST)),
        Some(7)
    );
    assert_eq!(
        abi.constant_word_named(ConstantName::new("function-entry:42")),
        None
    );
    let without_list = NativeAbi {
        type_error_list_constant_index: None,
        ..abi
    };
    assert_eq!(
        without_list.constant_word_named(ConstantName::new(TYPE_ERROR_EXPECTED_LIST)),
        None
    );
    Ok(())
}

#[cfg(target_arch = "x86_64")]
pub(super) fn native_entry(
    context: &mut ncl_object::ThreadContext,
    object: &ncl_object::Runtime,
    address: usize,
    argument: ncl_object::Word,
) -> Result<(ncl_sys::CodePtr, ncl_object::HeapRootedWord), Box<dyn std::error::Error>> {
    use ncl_asm_x86_64::{Assembler, Imm, Inst, Reg};
    use ncl_object::{HeapRootedWord, Word, make_closure, make_code_object};
    let mut assembler = Assembler::new();
    for instruction in [
        Inst::Push(Reg::Rbp),
        Inst::MovRR(Reg::Rdi, Reg::R15),
        Inst::MovRI(Reg::Rsi, Imm::I32(i32::try_from(argument.bits())?)),
        Inst::MovRI(Reg::Rdx, Imm::I32(1)),
        Inst::MovRI(Reg::R11, Imm::I64(i64::try_from(address)?)),
        Inst::CallReg(Reg::R11),
        Inst::MovRI(Reg::Rdx, Imm::I32(1)),
        Inst::Pop(Reg::Rbp),
        Inst::Ret,
    ] {
        assembler.emit(&instruction)?;
    }
    let bytes = assembler.bytes();
    let mut native =
        ncl_sys::alloc_code(bytes.len()).map_err(|error| format!("alloc code: {error:?}"))?;
    ncl_sys::write_code(&mut native, 0, bytes).map_err(|error| format!("write code: {error:?}"))?;
    ncl_sys::publish_code(&mut native).map_err(|error| format!("publish code: {error:?}"))?;
    let code = make_code_object(
        context,
        object,
        0,
        bytes.len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = make_closure(
        context,
        object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = HeapRootedWord::new(context, closure.as_word())?;
    Ok((native, function))
}

#[test]
#[cfg(target_arch = "x86_64")]
fn native_cons_heap_exhaustion_is_returned_by_function_caller()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::RuntimeFunctionCaller;
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, HeapRootedWord, MultipleValues,
        ObjectError, ThreadContext, Word, make_cons, typed::FunctionDesignator,
    };
    use ncl_sys::{HeapConfig, StorageCondition};

    let object = ncl_object::Runtime::with_config(HeapConfig {
        dynamic_space_size: 128 * 1024,
        bytes_considered_between_gcs: 128 * 1024,
    })?;
    let mut context = ThreadContext::new();
    context.register(&object)?;
    let (_native, function) = native_entry(
        &mut context,
        &object,
        ncl_sys::native_cons as *const () as usize,
        Word::NIL,
    )?;
    let live = HeapRootedWord::new(&context, Word::NIL)?;
    loop {
        match make_cons(&mut context, &object, Word::NIL, live.get()) {
            Ok(cons) => live.set(cons),
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => break,
            Err(error) => return Err(error.into()),
        }
    }
    let function = FunctionObject::try_from(function.get())?;
    let mut values = MultipleValues::new();
    values.set(&[Word::fixnum(42)]);
    assert!(!context.thread_access().runtime_error_pending());
    let result = RuntimeFunctionCaller.call_function(
        &mut context,
        &object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&[]),
        &mut values,
    );
    assert_eq!(
        result,
        Err(ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded
        ))
    );
    assert!(values.is_empty());
    assert_eq!(context.take_pending_condition(), None);
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn native_car_type_error_propagates_non_local_exit() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeFunctionCaller};
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, MultipleValues, ObjectError, Word,
        typed::FunctionDesignator,
    };
    let mut runtime = Runtime::new()?;
    let (_native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let function = FunctionObject::try_from(function.get())?;
    let mut values = MultipleValues::new();
    values.set(&[Word::fixnum(42)]);
    let result = RuntimeFunctionCaller.call_function(
        &mut runtime.context,
        &runtime.object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&[]),
        &mut values,
    );
    assert_eq!(result, Err(ObjectError::NonLocalExit));
    assert!(runtime.context.take_non_local_exit());
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("missing condition")?;
    assert!(
        ncl_conditions::condition_report(&runtime.context, condition)
            .is_some_and(|report| report.contains(" is not of type "))
    );
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn native_add_type_error_propagates_non_local_exit() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeFunctionCaller};
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, MultipleValues, ObjectError, Word,
        typed::FunctionDesignator,
    };
    let mut runtime = Runtime::new()?;
    let (_native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_add as *const () as usize,
        Word::NIL,
    )?;
    let function = FunctionObject::try_from(function.get())?;
    let mut values = MultipleValues::new();
    let result = RuntimeFunctionCaller.call_function(
        &mut runtime.context,
        &runtime.object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&[]),
        &mut values,
    );
    assert_eq!(result, Err(ObjectError::NonLocalExit));
    assert!(runtime.context.take_non_local_exit());
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("missing condition")?;
    assert!(
        ncl_conditions::condition_report(&runtime.context, condition)
            .is_some_and(|report| report.contains(" is not of type "))
    );
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn native_car_type_error_reports_missing_condition_converter()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::RuntimeFunctionCaller;
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, MultipleValues, ObjectError,
        ThreadContext, Word, typed::FunctionDesignator,
    };
    let object = ncl_object::Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&object)?;
    let (_native, function) = native_entry(
        &mut context,
        &object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let function = FunctionObject::try_from(function.get())?;
    let mut values = MultipleValues::new();
    values.set(&[Word::fixnum(42)]);
    let result = RuntimeFunctionCaller.call_function(
        &mut context,
        &object,
        FunctionDesignator::Function(function),
        FunctionArguments::new(&[]),
        &mut values,
    );
    assert_eq!(result, Err(ObjectError::Layout));
    assert!(values.is_empty());
    assert!(!context.take_non_local_exit());
    assert!(!context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn returning_handler_handles_native_car_type_error() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeFunctionCaller};
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, HeapRootedWord, MultipleValues, Word,
        typed::FunctionDesignator,
    };

    let mut runtime = Runtime::new()?;
    let handler = runtime.eval("(lambda (condition) (declare (ignore condition)) nil)")?;
    let handler = HeapRootedWord::new(&runtime.context, handler)?;
    let class = ncl_conditions::ConditionIdentifier::TypeError
        .class(&mut runtime.context, &runtime.object)
        .ok_or("TYPE-ERROR class is missing")?;
    let chain =
        ncl_conditions::push_handler(&mut runtime.context, &runtime.object, class, handler.get())?;
    let (_native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let function = FunctionObject::try_from(function.get())?;
    let mut values = MultipleValues::new();
    values.set(&[Word::fixnum(42)]);
    let result = runtime.with_evaluator_access(|runtime| {
        Ok(RuntimeFunctionCaller.call_function(
            &mut runtime.context,
            &runtime.object,
            FunctionDesignator::Function(function),
            FunctionArguments::new(&[]),
            &mut values,
        ))
    })?;
    ncl_conditions::pop_handler(&mut runtime.context, &runtime.object, chain);
    assert_eq!(result, Ok(Word::NIL));
    assert!(values.is_empty());
    assert!(!runtime.context.take_non_local_exit());
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_returns_after_native_car_handler() -> Result<(), Box<dyn std::error::Error>> {
    use crate::Runtime;
    use ncl_object::{HeapRootedWord, Word};
    use ncl_sys::{CodeObjectMetadata, SafepointMap};

    let mut runtime = Runtime::new()?;
    let handler = runtime.eval("(lambda (condition) (declare (ignore condition)) nil)")?;
    let handler = HeapRootedWord::new(&runtime.context, handler)?;
    let class = ncl_conditions::ConditionIdentifier::TypeError
        .class(&mut runtime.context, &runtime.object)
        .ok_or("TYPE-ERROR class is missing")?;
    let chain =
        ncl_conditions::push_handler(&mut runtime.context, &runtime.object, class, handler.get())?;
    let (native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "native-car-handled".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    let (value, _) = runtime.with_evaluator_access(|runtime| {
        runtime.invoke_compiled(&native, &metadata, function.get())
    })?;
    ncl_conditions::pop_handler(&mut runtime.context, &runtime.object, chain);
    assert_eq!(value, Word::NIL);
    assert!(!runtime.context.take_non_local_exit());
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_propagates_native_error_conversion_failure()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeError};
    use ncl_object::{LispError, ObjectError, ThreadContext, Word};
    use ncl_sys::{CodeObjectMetadata, SafepointMap};

    fn reject_conversion(
        _context: &mut ThreadContext,
        _runtime: &ncl_object::Runtime,
        _error: LispError,
    ) -> Result<Word, ObjectError> {
        Err(ObjectError::Layout)
    }

    let mut runtime = Runtime::new()?;
    let (native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "native-car-conversion-error".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    runtime
        .object
        .register_lisp_error_converter(reject_conversion);
    assert!(matches!(
        runtime.invoke_compiled(&native, &metadata, function.get()),
        Err(RuntimeError::Object(ObjectError::Layout))
    ));
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_preserves_unhandled_native_car_condition()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeError};
    use ncl_object::Word;
    use ncl_sys::{CodeObjectMetadata, SafepointMap};

    let mut runtime = Runtime::new()?;
    let (native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_car as *const () as usize,
        Word::fixnum(7),
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "native-car-error".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    assert!(matches!(
        runtime.invoke_compiled(&native, &metadata, function.get()),
        Err(RuntimeError::PendingCondition { report: Some(report), .. })
            if report.contains(" is not of type ")
    ));
    assert_eq!(runtime.context.take_pending(), None);
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_reports_native_cons_heap_exhaustion() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeError};
    use ncl_object::{HeapRootedWord, ObjectError, Word, make_cons, make_string};
    use ncl_sys::{CodeObjectMetadata, SafepointMap, StorageCondition};

    let mut runtime = Runtime::new()?;
    let (native, function) = native_entry(
        &mut runtime.context,
        &runtime.object,
        ncl_sys::native_cons as *const () as usize,
        Word::NIL,
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "native-cons-exhaustion".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    let mut strings = Vec::new();
    for size in [131_072, 8_192, 512, 32] {
        let contents = vec!['x'; size];
        loop {
            match make_string(&mut runtime.context, &runtime.object, &contents) {
                Ok(string) => strings.push(HeapRootedWord::new(&runtime.context, string)?),
                Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => break,
                Err(error) => return Err(error.into()),
            }
        }
    }
    let live = HeapRootedWord::new(&runtime.context, Word::NIL)?;
    loop {
        match make_cons(&mut runtime.context, &runtime.object, Word::NIL, live.get()) {
            Ok(cons) => live.set(cons),
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => break,
            Err(error) => return Err(error.into()),
        }
    }
    let result = runtime.with_evaluator_access(|runtime| {
        Ok(runtime.invoke_compiled(&native, &metadata, function.get()))
    })?;
    assert!(matches!(
        result,
        Err(RuntimeError::PendingCondition { condition, .. })
            if Some(condition.get()) == runtime.evaluator.storage_condition()
    ));
    assert!(!runtime.context.thread_access().runtime_error_pending());
    drop(strings);
    Ok(())
}

#[test]
fn native_abi_reports_control_context_offsets() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_codegen::ContextField;
    let object = ncl_object::Runtime::new()?;
    let functions = BTreeMap::new();
    let abi = NativeAbi {
        object: &object,
        functions: &functions,
        undefined_function_stub: 0,
        type_error_list_constant_index: None,
    };
    let layout = ncl_sys::thread_layout();
    for (field, expected) in [
        (ContextField::Handler, layout.handler),
        (ContextField::Cleanup, layout.cleanup),
        (ContextField::Catch, layout.catch),
        (ContextField::RuntimeErrorFlags, layout.runtime_error_flags),
    ] {
        assert_eq!(abi.field_offset(field)?, i32::try_from(expected)?);
    }
    Ok(())
}
