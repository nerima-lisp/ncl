use crate::{LispError, LispErrorConverter, ObjectError, Runtime, ThreadContext};

/// Turn a typed Lisp error into the pending condition of `ctx`.
pub(super) fn signal_lisp_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    converter: LispErrorConverter,
    error: LispError,
) -> Result<(), ObjectError> {
    let converted = converter(ctx, runtime, error);
    let converted_errors = ctx.take_pending_runtime_errors();
    ctx.set_pending_condition(converted?);
    if converted_errors.native.is_some() {
        return Err(ObjectError::Layout);
    }
    converted_errors.object.map_or(Ok(()), Err)
}
