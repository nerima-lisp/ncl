use std::ptr::NonNull;

use ncl_object::typed::ConditionErrorData;
use ncl_object::{HeapRootedWord, LispError, ObjectError, Runtime, ThreadContext, Word};
use ncl_sys::Thread;

/// Signal a `TYPE-ERROR` for a compiled type check.
///
/// Source-origin ids are not resolved by the current runtime metadata.
pub extern "C" fn ncl_signal_type_error(
    thread: NonNull<Thread>,
    datum: Word,
    expected_type: Word,
    _source_origin: i64,
) -> Word {
    ncl_sys::with_native_context(
        thread,
        |invocation: &mut crate::support::NativeInvocation<'_>| match signal_type_error(
            invocation.context,
            invocation.object,
            datum,
            expected_type,
        ) {
            Ok(value) => value,
            Err(error) => {
                invocation.context.set_pending(error);
                Word::NIL
            }
        },
    )
    .unwrap_or(Word::NIL)
}

/// Signal that a generated frame does not fit above the stack limit.
pub extern "C" fn ncl_signal_stack_exhausted(thread: NonNull<Thread>) -> Word {
    ncl_sys::with_native_context(
        thread,
        |invocation: &mut crate::support::NativeInvocation<'_>| {
            // A handler that leaves reports the exit it started as an error.
            if let Err(error) = signal_stack_exhausted(invocation.context) {
                crate::builtin_trampoline::record_boundary_error(invocation.context, error);
            }
            Word::NIL
        },
    )
    .unwrap_or(Word::NIL)
}

/// Offer the reserved `STORAGE-CONDITION` to the handlers, which run on the
/// reserve. A second exhaustion before their exit ends stops at the top level
/// without running them again.
pub fn signal_stack_exhausted(ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let condition = reserved_storage_condition(ctx).ok_or(ObjectError::Storage(
        ncl_sys::StorageCondition::ControlStackExhausted,
    ))?;
    if ctx.enter_stack_reserve() {
        return signal_rooted_condition(ctx, condition);
    }
    ctx.set_pending_condition(condition);
    // The values still hold the tag of the exit this exhaustion interrupted,
    // and a `catch` would take them for its own.
    ctx.set_multiple_value_area(&[condition])?;
    ncl_conditions::record_unhandled(ctx);
    ctx.set_pending(ObjectError::TypeError);
    Ok(())
}

pub fn signal_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    expected_type: Word,
) -> Result<Word, ObjectError> {
    let mut datum = datum;
    let mut expected_type = expected_type;
    let condition = ncl_object::with_root(ctx, &mut datum, |ctx, datum| {
        ncl_object::with_root(ctx, &mut expected_type, |ctx, expected_type| {
            condition_from_lisp_error(
                ctx,
                runtime,
                LispError::Condition(ConditionErrorData::TypeError {
                    datum: *datum,
                    expected_type: *expected_type,
                }),
            )
        })
    })?;
    signal_condition(ctx, condition)?;
    Ok(Word::NIL)
}

pub fn signal_lisp_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: LispError,
) -> Result<(), ObjectError> {
    let condition = condition_from_lisp_error(ctx, runtime, error)?;
    signal_condition(ctx, condition)
}

pub fn reserved_storage_condition(ctx: &ThreadContext) -> Option<Word> {
    ctx.evaluator_access::<crate::evaluator::EvaluatorAccess>()
        .and_then(|access| access.evaluator.storage_condition())
}

fn condition_from_lisp_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: LispError,
) -> Result<Word, ObjectError> {
    let Some(converter) = runtime.lisp_error_converter() else {
        return Err(ObjectError::Layout);
    };
    converter(ctx, runtime, error)
}

fn signal_condition(ctx: &mut ThreadContext, condition: Word) -> Result<(), ObjectError> {
    let condition = HeapRootedWord::new(ctx, condition)?;
    signal_rooted_condition(ctx, condition.get())
}

pub fn signal_rooted_condition(
    ctx: &mut ThreadContext,
    condition: Word,
) -> Result<(), ObjectError> {
    let condition = HeapRootedWord::new(ctx, condition)?;
    match ncl_conditions::error(ctx, condition.get()) {
        Ok(()) => Ok(()),
        Err(ncl_conditions::ConditionError::Unhandled) => {
            ctx.set_pending_condition(condition.get());
            ctx.set_pending(ObjectError::TypeError);
            Ok(())
        }
        Err(ncl_conditions::ConditionError::Object(error)) => Err(error),
        Err(_) => Err(ObjectError::Layout),
    }
}
