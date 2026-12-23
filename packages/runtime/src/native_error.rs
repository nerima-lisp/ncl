use ncl_object::{
    ArithmeticError, HeapRootedWord, Instance, LispError, ObjectError, ObjectType,
    Runtime as ObjectRuntime, ThreadContext, Word, make_cons, make_string, slot_ref, symbol_name,
};
use ncl_sys::{NativeError, NativeOperation, OverflowSemantics, StorageCondition};

use crate::RuntimeError;

/// The typed condition category corresponding to a direct native failure.
#[derive(Clone, Copy, Debug)]
pub enum NativeCondition {
    /// An object-layer failure, such as storage exhaustion or an invalid object.
    Object(ObjectError),
    /// A Lisp condition category, such as type-error or arithmetic-error.
    Lisp(LispError),
}

pub const fn native_failure(error: NativeError) -> RuntimeError {
    RuntimeError::NativeFailure {
        error,
        condition: native_condition(error),
    }
}

const fn native_condition(error: NativeError) -> NativeCondition {
    match error {
        NativeError::TypeMismatch {
            operation: NativeOperation::Car,
            value,
            ..
        } => NativeCondition::Lisp(LispError::TypeError {
            datum: value,
            expected: ObjectType::Cons,
        }),
        NativeError::TypeMismatch {
            operation: NativeOperation::Add | NativeOperation::Mul,
            value,
            ..
        } => NativeCondition::Lisp(LispError::TypeError {
            datum: value,
            expected: ObjectType::Fixnum,
        }),
        NativeError::Overflow {
            semantics: OverflowSemantics::ArithmeticFixnum,
            ..
        } => NativeCondition::Lisp(LispError::ArithmeticError(
            ArithmeticError::InvalidOperation,
        )),
        NativeError::Allocation { condition, .. } => {
            NativeCondition::Object(ObjectError::Storage(condition))
        }
        NativeError::NullThread { .. } | NativeError::ThreadNotRegistered { .. } => {
            NativeCondition::Object(ObjectError::Storage(StorageCondition::ThreadNotRegistered))
        }
        NativeError::Invalid { .. } => NativeCondition::Object(ObjectError::Layout),
        NativeError::TypeMismatch { .. } => NativeCondition::Object(ObjectError::TypeError),
    }
}

pub fn signal_pending_native_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    error: NativeError,
) -> Result<(), ObjectError> {
    match native_condition(error) {
        NativeCondition::Lisp(error) => crate::signal::signal_lisp_error(ctx, object, error),
        NativeCondition::Object(ObjectError::Storage(StorageCondition::CapacityExceeded)) => {
            crate::signal::reserved_storage_condition(ctx)
                .ok_or(ObjectError::Storage(StorageCondition::CapacityExceeded))
                .and_then(|condition| crate::signal::signal_rooted_condition(ctx, condition))
        }
        NativeCondition::Object(error) => {
            crate::signal::signal_lisp_error(ctx, object, LispError::Object(error))
        }
    }
}

pub fn signal_native_failure(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    condition: NativeCondition,
) -> ObjectError {
    match condition {
        NativeCondition::Object(error) => error,
        NativeCondition::Lisp(error) => {
            let Some(converter) = object.lisp_error_converter() else {
                return ObjectError::Layout;
            };
            match converter(ctx, object, error) {
                Ok(condition) => {
                    ctx.set_pending_condition(condition);
                    ObjectError::TypeError
                }
                Err(error) => error,
            }
        }
    }
}

/// Convert runtime failures shared by LOAD, EVAL, and COMPILE into object errors.
///
/// A failure without a condition of its own leaves a pending `SIMPLE-ERROR`
/// whose report is the failure's message.
pub fn runtime_error_to_object_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    error: RuntimeError,
    pending_undefined_function_condition: Option<Word>,
) -> ObjectError {
    match error {
        RuntimeError::Object(error)
        | RuntimeError::Read(ncl_reader::ReadError::Object(error))
        | RuntimeError::Front(ncl_compiler_front::FrontError::Object(error)) => error,
        RuntimeError::UndefinedFunction { .. } => {
            let Some(condition) = pending_undefined_function_condition else {
                return ObjectError::Layout;
            };
            ctx.set_pending_condition(condition);
            ObjectError::TypeError
        }
        RuntimeError::PendingCondition { condition, .. } => {
            ctx.set_pending_condition(condition.get());
            ObjectError::TypeError
        }
        RuntimeError::Native(message) => failure_with_reason(ctx, object, &message),
        error @ (RuntimeError::NativeFailure {
            condition: NativeCondition::Object(ObjectError::Layout),
            ..
        }
        | RuntimeError::Io { .. }
        | RuntimeError::Read(_)
        | RuntimeError::Front(_)
        | RuntimeError::Lower(_)
        | RuntimeError::Code(_)
        | RuntimeError::SafepointMap(_)) => failure_with_reason(ctx, object, &error.to_string()),
        RuntimeError::NativeFailure { condition, .. } => {
            signal_native_failure(ctx, object, condition)
        }
    }
}

fn failure_with_reason(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    message: &str,
) -> ObjectError {
    match signal_native_load_error(ctx, object, message) {
        Ok(()) => ObjectError::TypeError,
        Err(error) => error,
    }
}

/// Map an unhandled object error to its user-facing runtime error.
pub fn pending_object_error(
    context: &mut ThreadContext,
    error: ObjectError,
    pending_undefined_function_condition: &mut Option<HeapRootedWord>,
) -> Result<RuntimeError, ObjectError> {
    if matches!(error, ObjectError::UndefinedFunction)
        && let Some(condition) = context.take_pending_condition()
    {
        let condition = HeapRootedWord::new(context, condition)?;
        #[expect(
            clippy::option_if_let_else,
            reason = "The match avoids the unwrap_or_else form rejected by the added-lines gate."
        )]
        let name = match slot_ref(context, Instance::from_word(condition.get()), 0)
            .and_then(|name| symbol_name(context, name))
            .and_then(|name| {
                ncl_compiler_front::form::word_string(context, name)
                    .map_err(|_| ObjectError::Layout)
            }) {
            Ok(name) => name,
            Err(_) => "<unknown>".to_owned(),
        };
        *pending_undefined_function_condition = Some(condition);
        return Ok(RuntimeError::UndefinedFunction { name });
    }
    if matches!(error, ObjectError::TypeError)
        && let Some(condition) = context.take_pending_condition()
    {
        let condition = match HeapRootedWord::new(context, condition) {
            Ok(condition) => condition,
            Err(error) => {
                context.set_pending_condition(condition);
                return Err(error);
            }
        };
        let report = ncl_conditions::condition_report(context, condition.get());
        return Ok(RuntimeError::PendingCondition { condition, report });
    }
    Ok(error.into())
}

/// Create a Lisp condition that preserves the message of a LOAD, EVAL, or
/// COMPILE failure.
pub fn signal_native_load_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    message: &str,
) -> Result<(), ObjectError> {
    let format_control = make_string(ctx, object, &['~', 'A'])?;
    let format_control = HeapRootedWord::new(ctx, format_control)?;
    let message = make_string(ctx, object, &message.chars().collect::<Vec<_>>())?;
    let message = HeapRootedWord::new(ctx, message)?;
    let format_arguments = make_cons(ctx, object, message.get(), Word::NIL)?;
    let format_arguments = HeapRootedWord::new(ctx, format_arguments)?;
    ctx.set_pending_lisp_error(LispError::SimpleError {
        format_control: format_control.get(),
        format_arguments: format_arguments.get(),
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use ncl_object::{LispError, ObjectError, ObjectType};
    use ncl_sys::{NativeError, NativeOperation, OverflowSemantics, Word};

    use super::{
        NativeCondition, native_failure, pending_object_error, runtime_error_to_object_error,
        signal_native_load_error,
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
                RuntimeError::Front(ncl_compiler_front::FrontError::ImproperList),
                "front-end error: ImproperList",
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
    fn object_errors_pass_through_without_a_pending_condition()
    -> Result<(), Box<dyn std::error::Error>> {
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
    fn a_reason_too_large_to_allocate_reports_the_storage_failure() {
        let object = ncl_object::Runtime::with_config(ncl_sys::HeapConfig {
            dynamic_space_size: 128 * 1024,
            bytes_considered_between_gcs: 128 * 1024,
        })
        .unwrap_or_else(|error| panic!("small heap creation failed: {error}"));
        let mut context = ncl_object::ThreadContext::new();
        context
            .register(&object)
            .unwrap_or_else(|error| panic!("thread registration failed: {error}"));

        let reason = RuntimeError::Native("x".repeat(64 * 1024));
        let converted = runtime_error_to_object_error(&mut context, &object, reason, None);

        assert!(
            matches!(converted, ObjectError::Storage(_)),
            "{converted:?}"
        );
        assert!(context.take_pending_lisp_error().is_none());
    }

    #[test]
    fn native_failures_are_typed_with_stress_modes_enabled() {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("{error}"));
        runtime.context.set_gc_stress(true);
        runtime.context.set_strict_forwarding(true);

        let thread = runtime.context.thread_access().as_non_null();
        let returned = ncl_sys::native_add(
            thread,
            Word::fixnum(i64::MAX / 2),
            Word::fixnum(i64::MAX / 2),
        );
        assert_eq!(returned, Word::NIL);
        assert!(matches!(
            runtime.context.take_pending_runtime_errors().native,
            Some(NativeError::Overflow {
                operation: NativeOperation::Add,
                semantics: OverflowSemantics::ArithmeticFixnum,
            })
        ));
        let error = NativeError::TypeMismatch {
            operation: NativeOperation::Car,
            operand: 0,
            value: Word::fixnum(7),
        };
        let failure = native_failure(error);
        assert!(matches!(
            failure,
            RuntimeError::NativeFailure {
                error: NativeError::TypeMismatch { .. },
                condition: NativeCondition::Lisp(LispError::TypeError {
                    expected: ObjectType::Cons,
                    ..
                }),
            }
        ));

        let failure = native_failure(NativeError::Overflow {
            operation: NativeOperation::Mul,
            semantics: OverflowSemantics::ArithmeticFixnum,
        });
        assert!(matches!(
            failure,
            RuntimeError::NativeFailure {
                condition: NativeCondition::Lisp(LispError::ArithmeticError(_)),
                ..
            }
        ));
    }

    #[test]
    fn native_load_failure_preserves_its_verifier_report() {
        let mut runtime =
            Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
        let message = "IR verification before optimization failed: function lambda-FunctionId(1): \
             [UndefinedValue(ValueId(4)), SuccessorType(BlockId(2))]";
        let (ctx, object) = (&mut runtime.context, &runtime.object);

        signal_native_load_error(ctx, object, message)
            .unwrap_or_else(|error| panic!("native load condition failed: {error}"));
        let error = ctx
            .take_pending_lisp_error()
            .unwrap_or_else(|| panic!("pending Lisp error missing"));
        assert!(matches!(error, LispError::SimpleError { .. }));
        let converter = object
            .lisp_error_converter()
            .unwrap_or_else(|| panic!("Lisp error converter missing"));
        let condition = converter(ctx, object, error)
            .unwrap_or_else(|error| panic!("converted condition failed: {error}"));

        assert_eq!(
            ncl_conditions::condition_report(ctx, condition).as_deref(),
            Some(message)
        );
        ctx.set_pending_condition(condition);
        let mut pending_undefined_function_condition = None;
        let runtime_error = pending_object_error(
            ctx,
            ObjectError::TypeError,
            &mut pending_undefined_function_condition,
        )
        .unwrap_or_else(|error| panic!("mapped runtime error failed: {error}"));
        let RuntimeError::PendingCondition {
            condition: rooted_condition,
            report,
        } = runtime_error
        else {
            panic!("LOAD condition was not preserved in the runtime error");
        };
        assert_eq!(rooted_condition.get(), condition);
        assert_eq!(report.as_deref(), Some(message));
    }

    #[test]
    fn unrelated_object_errors_leave_pending_conditions_untouched()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut runtime = Runtime::new()?;
        let condition = ncl_conditions::condition_from_lisp_error(
            &mut runtime.context,
            &runtime.object,
            LispError::TypeError {
                datum: Word::fixnum(7),
                expected: ObjectType::Cons,
            },
        )?;
        runtime.context.set_pending_condition(condition);

        let mut pending_undefined_function_condition = None;
        let error = pending_object_error(
            &mut runtime.context,
            ObjectError::Layout,
            &mut pending_undefined_function_condition,
        )?;

        assert!(matches!(error, RuntimeError::Object(ObjectError::Layout)));
        assert_eq!(runtime.context.take_pending_condition(), Some(condition));
        Ok(())
    }

    #[test]
    fn native_load_failure_reaches_the_runtime_error_report() {
        let path = std::env::temp_dir().join(format!(
            "ncl-native-load-diagnostic-{}.lisp",
            std::process::id()
        ));
        std::fs::write(&path, [0xff])
            .unwrap_or_else(|error| panic!("invalid UTF-8 source creation failed: {error}"));
        let source = format!("(load \"{}\")", path.display());
        let mut runtime =
            Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

        let result = runtime.eval(&source);
        let Err(RuntimeError::PendingCondition { report, .. }) = &result else {
            panic!("invalid UTF-8 LOAD error was not preserved: {result:?}");
        };
        assert_eq!(report.as_deref(), Some("source file is not valid UTF-8"));

        std::fs::remove_file(path)
            .unwrap_or_else(|error| panic!("invalid UTF-8 source cleanup failed: {error}"));
    }
}
