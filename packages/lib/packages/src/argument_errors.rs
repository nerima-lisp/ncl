use ncl_object::{LispError, ObjectError, ObjectType, ThreadContext, Word};

/// Record the datum and expected type of a rejected argument for its `TYPE-ERROR`.
pub const fn type_error(ctx: &mut ThreadContext, datum: Word, expected: ObjectType) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    ObjectError::TypeError
}

#[cfg(test)]
#[path = "tests/argument_errors.rs"]
mod tests;
