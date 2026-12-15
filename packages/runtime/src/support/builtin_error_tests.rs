#[test]
fn builtin_conversion_exhaustion_signals_reserved_storage_condition()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{LispError, ObjectError, ThreadContext, Word};
    fn exhaust(
        _context: &mut ThreadContext,
        _object: &ncl_object::Runtime,
        _error: LispError,
    ) -> Result<Word, ObjectError> {
        Err(ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded,
        ))
    }
    let mut runtime = crate::Runtime::new()?;
    runtime.object.register_lisp_error_converter(exhaust);
    runtime.with_evaluator_access(|runtime| {
        crate::builtin_trampoline::signal_builtin_error(
            &mut runtime.context,
            &runtime.object,
            ObjectError::TypeError,
        );
        Ok(())
    })?;
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("missing condition")?;
    assert_eq!(Some(condition), runtime.evaluator.storage_condition());
    assert_eq!(
        ncl_conditions::condition_report(&runtime.context, condition).as_deref(),
        Some("STORAGE-CONDITION condition")
    );
    Ok(())
}

#[test]
fn builtin_error_without_converter_preserves_original_error()
-> Result<(), Box<dyn std::error::Error>> {
    fn exhaust(
        _context: &mut ncl_object::ThreadContext,
        _object: &ncl_object::Runtime,
        _error: ncl_object::LispError,
    ) -> Result<ncl_object::Word, ncl_object::ObjectError> {
        Err(ncl_object::ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded,
        ))
    }
    let object = ncl_object::Runtime::new()?;
    let mut context = ncl_object::ThreadContext::new();
    context.register(&object)?;
    crate::builtin_trampoline::signal_builtin_error(
        &mut context,
        &object,
        ncl_object::ObjectError::Layout,
    );
    assert_eq!(
        context.take_pending(),
        Some(ncl_object::ObjectError::Layout)
    );
    assert_eq!(context.take_pending_condition(), None);
    object.register_lisp_error_converter(exhaust);
    crate::builtin_trampoline::signal_builtin_error(
        &mut context,
        &object,
        ncl_object::ObjectError::TypeError,
    );
    assert_eq!(
        context.take_pending(),
        Some(ncl_object::ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded
        ))
    );
    assert_eq!(context.take_pending_condition(), None);
    Ok(())
}

#[test]
fn native_invalid_object_signals_error_condition() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{ObjectError, Word};
    use ncl_sys::{NativeError, NativeOperation};

    let mut runtime = crate::Runtime::new()?;
    let error = NativeError::Invalid {
        operation: NativeOperation::Car,
        value: Word::fixnum(7),
    };
    crate::native_error::signal_pending_native_error(&mut runtime.context, &runtime.object, error)?;
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("condition missing")?;
    let expected = ncl_conditions::ConditionIdentifier::Error
        .class(&mut runtime.context, &runtime.object)
        .ok_or("ERROR class missing")?;
    assert_eq!(
        ncl_conditions::condition_class_of(&runtime.context, condition)?,
        expected
    );
    Ok(())
}

#[test]
fn native_condition_conversion_preserves_converter_failure()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{LispError, ObjectError, ObjectType, ThreadContext, Word};

    fn reject(
        _context: &mut ThreadContext,
        _object: &ncl_object::Runtime,
        _error: LispError,
    ) -> Result<Word, ObjectError> {
        Err(ObjectError::Layout)
    }

    let object = ncl_object::Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&object)?;
    let condition = crate::NativeCondition::Lisp(LispError::TypeError {
        datum: Word::fixnum(7),
        expected: ObjectType::Cons,
    });
    assert_eq!(
        crate::native_error::signal_native_failure(&mut context, &object, condition),
        ObjectError::Layout
    );
    object.register_lisp_error_converter(reject);
    assert_eq!(
        crate::native_error::signal_native_failure(&mut context, &object, condition),
        ObjectError::Layout
    );
    assert_eq!(context.take_pending_condition(), None);
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_clears_unwind_after_pending_object_error()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{ObjectError, Word};
    use ncl_sys::{CodeObjectMetadata, SafepointMap, Thread};
    use std::ptr::NonNull;

    extern "C" fn record_object_error(thread: NonNull<Thread>, _argument: Word) -> Word {
        let _ =
            ncl_sys::with_native_context(thread, |invocation: &mut super::NativeInvocation<'_>| {
                invocation.context.set_pending(ObjectError::Layout);
                invocation.context.set_non_local_exit(true);
            });
        Word::NIL
    }

    let mut runtime = crate::Runtime::new()?;
    let (native, function) = super::native_abi_tests::native_entry(
        &mut runtime.context,
        &runtime.object,
        record_object_error as *const () as usize,
        Word::NIL,
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "pending-object-error".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    for nested in [false, true] {
        let thread = runtime.context.thread_access().as_non_null();
        let mut marker = ();
        if nested {
            let _ =
                ncl_sys::replace_native_context(thread, Some(NonNull::from(&mut marker).cast()));
        }
        let result = runtime.invoke_compiled(&native, &metadata, function.get());
        let _ = ncl_sys::replace_native_context(thread, None);
        assert!(matches!(
            result,
            Err(crate::RuntimeError::Object(ObjectError::Layout))
        ));
        assert_eq!(runtime.context.take_non_local_exit(), nested);
        assert_eq!(runtime.context.take_pending(), None);
    }
    Ok(())
}

#[test]
fn pending_condition_is_retained_when_root_registration_fails()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{ObjectError, ThreadContext, Word};
    let _object = ncl_object::Runtime::new()?;
    let mut context = ThreadContext::new();
    context.set_pending_condition(Word::NIL);
    let result =
        crate::native_error::pending_object_error(&mut context, ObjectError::TypeError, &mut None);
    assert!(matches!(result, Err(ObjectError::Layout)));
    assert_eq!(context.take_pending_condition(), Some(Word::NIL));
    Ok(())
}

#[test]
#[cfg(target_arch = "x86_64")]
fn compiled_entry_propagates_object_error_from_condition_converter()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{LispError, ObjectError, ThreadContext, Word};
    use ncl_sys::{CodeObjectMetadata, SafepointMap, Thread};
    use std::ptr::NonNull;

    extern "C" fn record_lisp_error(thread: NonNull<Thread>, _argument: Word) -> Word {
        let _ =
            ncl_sys::with_native_context(thread, |invocation: &mut super::NativeInvocation<'_>| {
                invocation
                    .context
                    .set_pending_lisp_error(LispError::EndOfFile);
            });
        Word::NIL
    }
    fn convert_with_object_error(
        context: &mut ThreadContext,
        object: &ncl_object::Runtime,
        error: LispError,
    ) -> Result<Word, ObjectError> {
        let condition = ncl_conditions::condition_from_lisp_error(context, object, error)?;
        context.set_pending(ObjectError::Layout);
        Ok(condition)
    }

    let mut runtime = crate::Runtime::new()?;
    let (native, function) = super::native_abi_tests::native_entry(
        &mut runtime.context,
        &runtime.object,
        record_lisp_error as *const () as usize,
        Word::NIL,
    )?;
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: native.as_slice().len(),
        frame_words: 0,
        function_name: "pending-condition-conversion".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: SafepointMap::default(),
        debug_table: Vec::new(),
    };
    runtime
        .object
        .register_lisp_error_converter(convert_with_object_error);
    assert!(matches!(
        runtime.invoke_compiled(&native, &metadata, function.get()),
        Err(crate::RuntimeError::Object(ObjectError::Layout))
    ));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("condition missing")?;
    let class = ncl_conditions::ConditionIdentifier::EndOfFile
        .class(&mut runtime.context, &runtime.object)
        .ok_or("END-OF-FILE class missing")?;
    assert_eq!(
        ncl_conditions::condition_class_of(&runtime.context, condition)?,
        class
    );
    Ok(())
}
#[test]
fn non_simple_type_conditions_are_preserved() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeError, native_error::pending_object_error};
    use ncl_object::{LispError, ObjectError};
    let mut runtime = Runtime::new()?;
    let condition = ncl_conditions::condition_from_lisp_error(
        &mut runtime.context,
        &runtime.object,
        LispError::ProgramError(ncl_object::ProgramError::UnknownKeyword),
    )?;
    runtime.context.set_pending_condition(condition);

    let mut pending_undefined_function_condition = None;
    let error = pending_object_error(
        &mut runtime.context,
        ObjectError::TypeError,
        &mut pending_undefined_function_condition,
    )?;

    assert!(
        matches!(error, RuntimeError::PendingCondition { condition: rooted, .. } if rooted.get() == condition)
    );
    assert_eq!(runtime.context.take_pending_condition(), None);
    Ok(())
}

#[test]
fn pending_native_type_error_records_an_unhandled_exit() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, native_error::signal_pending_native_error};
    use ncl_object::{ObjectError, Word};
    use ncl_sys::{NativeError, NativeOperation};
    let mut runtime = Runtime::new()?;
    let error = NativeError::TypeMismatch {
        operation: NativeOperation::Car,
        operand: 0,
        value: Word::fixnum(7),
    };

    assert!(matches!(
        signal_pending_native_error(&mut runtime.context, &runtime.object, error),
        Ok(())
    ));
    assert!(runtime.context.take_non_local_exit());
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    assert!(runtime.context.take_pending_condition().is_some());
    Ok(())
}

#[test]
fn pending_native_capacity_error_signals_reserved_condition()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, native_error::signal_pending_native_error};
    use ncl_object::ObjectError;
    use ncl_sys::{NativeError, NativeOperation};
    let mut runtime = Runtime::new()?;
    runtime.context.collect(true)?;
    let error = NativeError::Allocation {
        operation: NativeOperation::Cons,
        condition: ncl_sys::StorageCondition::CapacityExceeded,
    };

    runtime.with_evaluator_access(|runtime| {
        assert!(matches!(
            signal_pending_native_error(&mut runtime.context, &runtime.object, error),
            Ok(())
        ));
        assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
        let condition = runtime.context.take_pending_condition();
        assert_eq!(condition, runtime.evaluator.storage_condition());
        assert!(condition.is_some());
        assert!(runtime.context.take_non_local_exit());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn pending_native_capacity_error_without_runtime_is_reported()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, native_error::signal_pending_native_error};
    use ncl_object::ObjectError;
    use ncl_sys::{NativeError, NativeOperation};
    let runtime = Runtime::new()?;
    let mut context = ncl_object::ThreadContext::new();
    let error = NativeError::Allocation {
        operation: NativeOperation::Cons,
        condition: ncl_sys::StorageCondition::CapacityExceeded,
    };
    assert!(matches!(
        signal_pending_native_error(&mut context, &runtime.object, error),
        Err(ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded
        ))
    ));
    Ok(())
}

#[test]
fn pending_native_invalid_allocation_signals_storage_condition()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Runtime, native_error::signal_pending_native_error};
    use ncl_sys::{NativeError, NativeOperation};
    let mut runtime = Runtime::new()?;
    let error = NativeError::Allocation {
        operation: NativeOperation::Cons,
        condition: ncl_sys::StorageCondition::InvalidSize,
    };
    assert!(matches!(
        signal_pending_native_error(&mut runtime.context, &runtime.object, error),
        Ok(())
    ));
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("storage condition missing")?;
    assert_eq!(
        ncl_conditions::condition_report(&runtime.context, condition).as_deref(),
        Some("STORAGE-CONDITION condition")
    );
    Ok(())
}

#[test]
fn undefined_function_condition_survives_runtime_error_conversion()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::{CellError, LispError, ObjectError, Word};
    let mut runtime = crate::Runtime::new()?;
    let condition = ncl_conditions::condition_from_lisp_error(
        &mut runtime.context,
        &runtime.object,
        LispError::CellError(CellError::UndefinedFunction { name: Word::NIL }),
    )?;
    let missing = crate::RuntimeError::UndefinedFunction {
        name: "NIL".to_owned(),
    };
    assert_eq!(
        crate::native_error::runtime_error_to_object_error(
            &mut runtime.context,
            &runtime.object,
            missing,
            None
        ),
        ObjectError::Layout
    );
    let missing = crate::RuntimeError::UndefinedFunction {
        name: "NIL".to_owned(),
    };
    assert_eq!(
        crate::native_error::runtime_error_to_object_error(
            &mut runtime.context,
            &runtime.object,
            missing,
            Some(condition)
        ),
        ObjectError::TypeError
    );
    let mut pending = None;
    let result = crate::native_error::pending_object_error(
        &mut runtime.context,
        ObjectError::UndefinedFunction,
        &mut pending,
    )?;
    assert!(matches!(
        result,
        crate::RuntimeError::UndefinedFunction { .. }
    ));
    assert_eq!(
        pending.as_ref().map(ncl_object::HeapRootedWord::get),
        Some(condition)
    );
    Ok(())
}

#[test]
fn native_load_error_without_registered_context_is_reported()
-> Result<(), Box<dyn std::error::Error>> {
    let object = ncl_object::Runtime::new()?;
    let mut context = ncl_object::ThreadContext::new();
    assert!(
        crate::native_error::signal_native_load_error(&mut context, &object, "missing").is_err()
    );
    assert!(context.take_pending_lisp_error().is_none());
    Ok(())
}

#[test]
fn condition_message_fallback_preserves_an_unreportable_condition()
-> Result<(), Box<dyn std::error::Error>> {
    let object = ncl_object::Runtime::new()?;
    let mut context = ncl_object::ThreadContext::new();
    context.register(&object)?;
    let malformed =
        ncl_object::make_instance(&mut context, &object, ncl_object::Word::fixnum(7), &[])?
            .as_word();
    context.set_pending_condition(malformed);
    assert_eq!(
        super::pending_condition_message(&mut context, || "fallback".to_owned()),
        "fallback"
    );
    assert_eq!(context.take_pending_condition(), Some(malformed));
    assert_eq!(
        super::pending_condition_message(&mut context, || "no condition".to_owned()),
        "no condition"
    );
    Ok(())
}

#[path = "macro_call_tests.rs"]
mod macro_call_tests;
