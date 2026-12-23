//! Condition handlers around a native entry that signals.

use super::native_entry;

/// Returns normally, so it declines (CLHS 9.1.4).
const DECLINING_HANDLER: &str = "(lambda (condition) (declare (ignore condition)) nil)";

/// Transfers control to the `CONTINUE` restart installed around the call.
const TRANSFERRING_HANDLER: &str = "#'continue";

/// Preloaded into the caller's buffer, distinct from the restart's marker.
const STALE_VALUE: ncl_object::Word = ncl_object::Word::fixnum(99);

/// The runtime, the call result, and the caller's value buffer.
type CarCall = (
    crate::Runtime,
    Result<ncl_object::Word, ncl_object::ObjectError>,
    ncl_object::MultipleValues,
);

/// Call `(car 7)` through a native entry under a TYPE-ERROR handler.
fn call_native_car_under_handler(handler: &str) -> Result<CarCall, Box<dyn std::error::Error>> {
    use crate::{Runtime, RuntimeFunctionCaller};
    use ncl_object::{
        FunctionArguments, FunctionCaller, FunctionObject, HeapRootedWord, MultipleValues, Word,
        make_string, typed::FunctionDesignator,
    };

    let mut runtime = Runtime::new()?;
    let handler = runtime.eval(handler)?;
    let handler = HeapRootedWord::new(&runtime.context, handler)?;
    let name = make_string(
        &mut runtime.context,
        &runtime.object,
        &"CONTINUE".chars().collect::<Vec<_>>(),
    )?;
    let restart = ncl_conditions::push_restart(
        &mut runtime.context,
        &runtime.object,
        name,
        Word::fixnum(42),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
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
    values.set(&[STALE_VALUE]);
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
    ncl_conditions::pop_restart(&mut runtime.context, restart);
    Ok((runtime, result, values))
}

#[test]
fn declining_handler_leaves_native_car_type_error_unhandled()
-> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::ObjectError;

    let (mut runtime, result, values) = call_native_car_under_handler(DECLINING_HANDLER)?;
    assert_eq!(result, Err(ObjectError::NonLocalExit));
    // The exit carries the thread's values: the declining handler's NIL.
    assert_eq!(values.as_slice(), &[ncl_object::Word::NIL]);
    assert!(runtime.context.take_non_local_exit());
    assert_eq!(runtime.context.take_pending(), Some(ObjectError::TypeError));
    assert!(!runtime.context.thread_access().runtime_error_pending());
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or("the unhandled condition is missing")?;
    let class = ncl_conditions::ConditionIdentifier::TypeError
        .class(&mut runtime.context, &runtime.object)
        .ok_or("TYPE-ERROR class is missing")?;
    assert_eq!(
        ncl_conditions::condition_class_of(&runtime.context, condition)?,
        class
    );
    Ok(())
}

#[test]
fn transferring_handler_handles_native_car_type_error() -> Result<(), Box<dyn std::error::Error>> {
    use ncl_object::ObjectError;

    let (mut runtime, result, values) = call_native_car_under_handler(TRANSFERRING_HANDLER)?;
    assert_eq!(result, Err(ObjectError::NonLocalExit));
    assert_eq!(values.len(), 1);
    assert_ne!(values.as_slice(), &[STALE_VALUE]);
    assert!(runtime.context.take_non_local_exit());
    assert_eq!(runtime.context.take_pending(), None);
    assert_eq!(runtime.context.take_pending_condition(), None);
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

/// The runtime and the compiled invocation's primary value or failure.
type CompiledCarCall = (
    crate::Runtime,
    Result<ncl_object::Word, crate::RuntimeError>,
);

/// Invoke `(car 7)` as a top-level compiled entry under a TYPE-ERROR handler.
fn invoke_compiled_car_under_handler(
    handler: &str,
) -> Result<CompiledCarCall, Box<dyn std::error::Error>> {
    use crate::Runtime;
    use ncl_object::{HeapRootedWord, Word, make_string};
    use ncl_sys::{CodeObjectMetadata, SafepointMap};

    let mut runtime = Runtime::new()?;
    let handler = runtime.eval(handler)?;
    let handler = HeapRootedWord::new(&runtime.context, handler)?;
    let name = make_string(
        &mut runtime.context,
        &runtime.object,
        &"CONTINUE".chars().collect::<Vec<_>>(),
    )?;
    let restart = ncl_conditions::push_restart(
        &mut runtime.context,
        &runtime.object,
        name,
        Word::fixnum(42),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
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
    let result = runtime
        .with_evaluator_access(|runtime| {
            runtime.invoke_compiled(&native, &metadata, function.get())
        })
        .map(|(value, _)| value);
    ncl_conditions::pop_handler(&mut runtime.context, &runtime.object, chain);
    ncl_conditions::pop_restart(&mut runtime.context, restart);
    Ok((runtime, result))
}

#[test]
fn compiled_entry_reports_native_car_error_after_a_declining_handler()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::RuntimeError;

    let (mut runtime, result) = invoke_compiled_car_under_handler(DECLINING_HANDLER)?;
    let Err(RuntimeError::PendingCondition { condition, .. }) = result else {
        return Err(format!("expected an unhandled condition, got {result:?}").into());
    };
    let class = ncl_conditions::ConditionIdentifier::TypeError
        .class(&mut runtime.context, &runtime.object)
        .ok_or("TYPE-ERROR class is missing")?;
    assert_eq!(
        ncl_conditions::condition_class_of(&runtime.context, condition.get())?,
        class
    );
    assert!(!runtime.context.take_non_local_exit());
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
fn compiled_entry_returns_after_a_transferring_native_car_handler()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::RuntimeError;
    use ncl_object::ObjectError;

    let (mut runtime, result) = invoke_compiled_car_under_handler(TRANSFERRING_HANDLER)?;
    // The entry returns with the exit pending, and no native caller can take it.
    assert!(
        matches!(result, Err(RuntimeError::Object(ObjectError::ControlError))),
        "{result:?}"
    );
    assert_eq!(runtime.context.take_pending_condition(), None);
    assert!(!runtime.context.take_non_local_exit());
    assert!(!runtime.context.thread_access().runtime_error_pending());
    Ok(())
}

#[test]
fn signalling_a_value_that_is_not_a_condition_is_rejected() -> Result<(), crate::RuntimeError> {
    let mut runtime = crate::Runtime::new()?;
    assert_eq!(
        crate::signal::signal_rooted_condition(&mut runtime.context, ncl_object::Word::fixnum(1)),
        Err(ncl_object::ObjectError::Layout)
    );
    Ok(())
}
