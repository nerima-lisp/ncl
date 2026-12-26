use ncl_object::{LispError, ObjectError};
use ncl_sys::{NativeError, NativeOperation, StorageCondition, Word};

use super::{
    native_condition, native_failure, runtime_error_to_object_error, signal_native_failure,
};
use crate::{Runtime, RuntimeError};

fn pending_report(runtime: &mut Runtime) -> Result<Option<String>, ObjectError> {
    let (ctx, object) = (&mut runtime.context, &runtime.object);
    let Some(error) = ctx.take_pending_lisp_error() else {
        return Ok(None);
    };
    assert!(matches!(error, LispError::SimpleError { .. }));
    let converter = object.lisp_error_converter().ok_or(ObjectError::Layout)?;
    let condition = converter(ctx, object, error)?;
    Ok(ncl_conditions::condition_report(ctx, condition))
}

#[test]
fn failures_without_a_condition_keep_their_reason() -> Result<(), Box<dyn std::error::Error>> {
    let verifier = "IR verification before optimization failed: function f: []";
    let invalid = NativeError::Invalid {
        operation: NativeOperation::Car,
        value: Word::fixnum(7),
    };
    for (error, expected) in [
        (RuntimeError::Native(verifier.to_owned()), verifier),
        (
            RuntimeError::Read(ncl_reader::ReadError::UnmatchedRightParen),
            "read error: UnmatchedRightParen",
        ),
        (
            RuntimeError::Front(ncl_compiler_front::FrontError::UnsupportedLiteral),
            "front-end error: UnsupportedLiteral",
        ),
        (
            RuntimeError::Lower(ncl_compiler_front::LowerError::Ir {
                detail: "bad block".to_owned(),
            }),
            "lowering error: Ir { detail: \"bad block\" }",
        ),
        (native_failure(invalid), "native failure Invalid"),
    ] {
        let mut runtime = Runtime::new()?;
        runtime.context.set_gc_stress(true);
        runtime.context.set_strict_forwarding(true);
        let converted =
            runtime_error_to_object_error(&mut runtime.context, &runtime.object, error, None);

        assert_eq!(converted, ObjectError::TypeError);
        let report = pending_report(&mut runtime)?;
        assert!(
            report
                .as_deref()
                .is_some_and(|report| report.starts_with(expected)),
            "{expected}: {report:?}"
        );
    }
    Ok(())
}

#[test]
fn an_ill_formed_form_becomes_a_program_error_that_keeps_its_reason()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let error = RuntimeError::Front(ncl_compiler_front::FrontError::ImproperList);
    let converted =
        runtime_error_to_object_error(&mut runtime.context, &runtime.object, error, None);

    assert_eq!(converted, ObjectError::TypeError);
    let condition = runtime
        .context
        .take_pending_condition()
        .ok_or(ObjectError::Layout)?;
    let class = ncl_conditions::condition_class_of(&runtime.context, condition)?;
    let expected = ncl_conditions::ConditionIdentifier::SimpleProgramError
        .class(&mut runtime.context, &runtime.object)
        .ok_or(ObjectError::Layout)?;
    assert_eq!(class.as_word(), expected.as_word());
    assert_eq!(
        ncl_conditions::condition_report(&runtime.context, condition).as_deref(),
        Some("front-end error: ImproperList")
    );
    Ok(())
}

#[test]
fn object_errors_pass_through_without_a_pending_condition() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    for error in [
        RuntimeError::Object(ObjectError::NonLocalExit),
        RuntimeError::Read(ncl_reader::ReadError::Object(ObjectError::NonLocalExit)),
        RuntimeError::Front(ncl_compiler_front::FrontError::Object(
            ObjectError::NonLocalExit,
        )),
    ] {
        let converted =
            runtime_error_to_object_error(&mut runtime.context, &runtime.object, error, None);

        assert_eq!(converted, ObjectError::NonLocalExit);
        assert_eq!(pending_report(&mut runtime)?, None);
    }
    Ok(())
}

#[test]
fn a_reason_too_large_to_allocate_reports_the_storage_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let object = ncl_object::Runtime::with_config(ncl_sys::HeapConfig {
        dynamic_space_size: 128 * 1024,
        bytes_considered_between_gcs: 128 * 1024,
    })?;
    let mut context = ncl_object::ThreadContext::new();
    context.register(&object)?;

    let reason = RuntimeError::Native("x".repeat(64 * 1024));
    let converted = runtime_error_to_object_error(&mut context, &object, reason, None);

    assert!(
        matches!(converted, ObjectError::Storage(_)),
        "{converted:?}"
    );
    assert!(context.take_pending_lisp_error().is_none());
    Ok(())
}

#[test]
fn every_native_failure_has_its_condition() {
    let value = Word::fixnum(7);
    let fixnum_expected = format!("Lisp(TypeError {{ datum: {value:?}, expected: Fixnum }})");
    let mismatch = |operation| NativeError::TypeMismatch {
        operation,
        operand: 0,
        value,
    };
    for (error, expected) in [
        (mismatch(NativeOperation::Add), fixnum_expected.as_str()),
        (mismatch(NativeOperation::Mul), fixnum_expected.as_str()),
        (
            NativeError::NullThread {
                operation: NativeOperation::Car,
            },
            "Object(Storage(ThreadNotRegistered))",
        ),
        (
            NativeError::ThreadNotRegistered {
                operation: NativeOperation::Car,
            },
            "Object(Storage(ThreadNotRegistered))",
        ),
        (mismatch(NativeOperation::Sub), "Object(TypeError)"),
    ] {
        assert_eq!(
            format!("{:?}", native_condition(error)),
            expected,
            "{error:?}"
        );
    }
}

#[test]
fn an_object_condition_is_signalled_as_its_own_error() -> Result<(), ObjectError> {
    let mut runtime = Runtime::new().map_err(|_error| ObjectError::Layout)?;
    let error = ObjectError::Storage(StorageCondition::CapacityExceeded);
    let signalled = signal_native_failure(
        &mut runtime.context,
        &runtime.object,
        crate::NativeCondition::Object(error),
    );
    assert_eq!(signalled, error);
    Ok(())
}
