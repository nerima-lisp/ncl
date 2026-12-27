//! Reproductions of overlapping native callback borrows.

use ncl_object::{ObjectError, ThreadContext, Word};
use ncl_sys::Thread;
use std::ptr::NonNull;

struct Invocation<'a> {
    context: &'a mut ThreadContext,
}

fn callback(thread: NonNull<Thread>) {
    assert!(
        ncl_sys::with_native_context(thread, |invocation: &mut Invocation<'_>| {
            invocation.context.set_pending_condition(Word::fixnum(1));
            invocation.context.set_pending(ObjectError::Layout);
        })
        .is_some()
    );
}

fn call_with_context(context: &mut ThreadContext, thread: NonNull<Thread>) {
    callback(thread);
    assert_eq!(context.take_pending_condition(), Some(Word::fixnum(1)));
}

#[test]
fn callback_overlaps_the_context_argument() {
    let mut context = ThreadContext::new();
    let thread = context.thread_access().as_non_null();
    let mut invocation = Invocation {
        context: &mut context,
    };
    let previous =
        ncl_sys::replace_native_context(thread, Some(NonNull::from(&mut invocation).cast()));
    call_with_context(invocation.context, thread);
    let _ = ncl_sys::replace_native_context(thread, previous);
}

#[test]
fn callback_invalidates_the_thread_pointer() {
    let mut context = ThreadContext::new();
    let thread = context.thread_access().as_non_null();
    let mut invocation = Invocation {
        context: &mut context,
    };
    let previous =
        ncl_sys::replace_native_context(thread, Some(NonNull::from(&mut invocation).cast()));
    callback(thread);
    let _ = ncl_sys::replace_native_context(thread, previous);
    assert_eq!(context.take_pending(), Some(ObjectError::Layout));
}
