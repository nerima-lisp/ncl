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

#[test]
#[cfg(target_arch = "x86_64")]
fn native_cons_heap_exhaustion_is_returned_by_function_caller()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::RuntimeFunctionCaller;
    use ncl_asm_x86_64::{Assembler, Imm, Inst, Reg};
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, HeapRootedWord, MultipleValues,
        ObjectError, ThreadContext, Word, make_closure, make_code_object, make_cons,
        typed::FunctionDesignator,
    };
    use ncl_sys::{HeapConfig, StorageCondition};

    let object = ncl_object::Runtime::with_config(HeapConfig {
        dynamic_space_size: 128 * 1024,
        bytes_considered_between_gcs: 128 * 1024,
    })?;
    let mut context = ThreadContext::new();
    context.register(&object)?;
    let mut assembler = Assembler::new();
    for instruction in [
        Inst::Push(Reg::Rbp),
        Inst::MovRR(Reg::Rdi, Reg::R15),
        Inst::MovRI(Reg::Rsi, Imm::I32(1)),
        Inst::MovRI(Reg::Rdx, Imm::I32(1)),
        Inst::MovRI(
            Reg::R11,
            Imm::I64(i64::try_from(ncl_sys::native_cons as *const () as usize)?),
        ),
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
        &mut context,
        &object,
        0,
        bytes.len(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let closure = make_closure(
        &mut context,
        &object,
        native.address(),
        Word::NIL,
        Word::NIL,
        code,
        &[],
    )?;
    let function = HeapRootedWord::new(&context, closure.as_word())?;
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
    assert_eq!(result, Err(ObjectError::Layout));
    assert!(values.is_empty());
    assert_eq!(context.take_pending_condition(), None);
    Ok(())
}
