use crate::Thread;
use std::ptr::NonNull;

/// Run a callback with the opaque context installed for synchronous native execution.
pub fn with_native_context<T, R>(
    thread: NonNull<Thread>,
    callback: impl FnOnce(&mut T) -> R,
) -> Option<R> {
    // SAFETY: native callbacks receive the live thread pointer supplied by the invocation ABI.
    let context = unsafe { thread.as_ptr().as_ref()?.native_context()? };
    // SAFETY: the installing caller keeps the context live for the invocation.
    Some(callback(unsafe { &mut *context.as_ptr().cast::<T>() }))
}

/// Replace the opaque context installed for synchronous native execution.
/// Returns the previous context, which the caller must restore.
#[must_use]
pub fn replace_native_context(
    thread: NonNull<Thread>,
    context: Option<NonNull<()>>,
) -> Option<NonNull<()>> {
    // SAFETY: native callbacks receive the live thread pointer supplied by the invocation ABI.
    unsafe { thread.as_ptr().as_mut()?.replace_native_context(context) }
}

struct NativeContextGuard {
    thread: NonNull<Thread>,
    previous: Option<NonNull<()>>,
}

impl Drop for NativeContextGuard {
    fn drop(&mut self) {
        let _ = replace_native_context(self.thread, self.previous);
    }
}

/// Enter native code with this invocation installed, then restore the previous context.
pub fn enter_with_native_context<T, R>(
    thread: NonNull<Thread>,
    invocation: &mut T,
    enter: impl FnOnce(NonNull<Thread>) -> R,
) -> (R, bool) {
    let previous = replace_native_context(thread, Some(NonNull::from(invocation).cast()));
    let guard = NativeContextGuard { thread, previous };
    let result = enter(thread);
    drop(guard);
    (result, previous.is_some())
}
