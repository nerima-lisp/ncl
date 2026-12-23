//! The builtin a compiled function calls when its argument count does not fit.

use ncl_object::{LispError, ProgramError, Word};
use ncl_sys::Thread;
use std::ptr::NonNull;

use super::{dispatch_impl, record_boundary_error};
use crate::support::NativeInvocation;

/// Signal `program-error`. `minimum` is a fixnum; `maximum` is a fixnum, or
/// `nil` when the lambda list has no upper bound.
pub(super) extern "C" fn wrong_argument_count_native(
    thread_ptr: *mut Thread,
    minimum: u64,
    maximum: u64,
    _a2: u64,
    _a3: u64,
    _rest: u64,
    _argc: u64,
    _start: u64,
) -> u64 {
    let count = |bits| {
        Word::from_bits(bits)
            .as_fixnum()
            .and_then(|value| usize::try_from(value).ok())
    };
    let nil = Word::NIL.bits();
    let Some(thread) = NonNull::new(thread_ptr) else {
        return nil;
    };
    let signalled =
        ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
            let error = LispError::ProgramError(ProgramError::WrongNumberOfArguments {
                minimum: count(minimum).unwrap_or_default(),
                maximum: count(maximum),
            });
            match ncl_conditions::condition_from_lisp_error(
                invocation.context,
                invocation.object,
                error,
            ) {
                Ok(condition) => {
                    dispatch_impl::signal_condition_error(
                        invocation.context,
                        condition,
                        ncl_object::ObjectError::TypeError,
                    )
                    .value
                }
                Err(error) => {
                    record_boundary_error(invocation.context, error);
                    nil
                }
            }
        });
    signalled.unwrap_or(nil)
}
