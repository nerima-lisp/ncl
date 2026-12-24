use ncl_conditions::{ConditionError, cerror};
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    HeapRootedWord, LispError, ObjectError, PackageError, Runtime, ThreadContext, Word,
};

/// Signal a `PACKAGE-ERROR` about `package`, returning when its `CONTINUE` restart is invoked.
///
/// A handler can collect, so the caller roots every word it uses afterwards. Without a
/// condition layer there is no handler to ask, and the error is returned at once.
///
/// # Errors
/// Returns [`ObjectError::NonLocalExit`] when a handler transferred control elsewhere,
/// [`ObjectError::PackageConflict`] when none did, and the failure of signaling otherwise.
pub fn correctable_package_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    kind: PackageError,
    package: Word,
) -> Result<(), ObjectError> {
    let Some(converter) = runtime.lisp_error_converter() else {
        return Err(ObjectError::PackageConflict);
    };
    let error = LispError::Condition(ConditionErrorData::PackageError { kind, package });
    let condition = converter(ctx, runtime, error)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    match cerror(ctx, runtime, Word::NIL, condition.get()) {
        Ok(()) if ctx.is_unwinding() => Err(ObjectError::NonLocalExit),
        Ok(()) => Ok(()),
        Err(ConditionError::Object(error)) => Err(error),
        Err(
            ConditionError::Unhandled
            | ConditionError::NotACondition
            | ConditionError::RestartNotFound
            | ConditionError::ChainCorrupt,
        ) => {
            ctx.take_pending();
            ctx.take_non_local_exit();
            ctx.set_pending_condition(condition.get());
            Err(ObjectError::PackageConflict)
        }
    }
}
