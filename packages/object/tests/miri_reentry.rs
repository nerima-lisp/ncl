//! Evaluator access and native context restoration across re-entry.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;

use ncl_object::{ObjectError, ThreadContext, Word};
use ncl_sys::Thread;

struct State {
    calls: Cell<u8>,
}

struct Invocation<'a> {
    context: &'a mut ThreadContext,
}

fn enter(context: &mut ThreadContext, depth: u8) {
    let thread = context.thread_access().as_non_null();
    let mut invocation = Invocation { context };
    let ((), had_caller) = ncl_sys::enter_with_native_context(thread, &mut invocation, |thread| {
        callback(thread, depth);
    });
    assert_eq!(had_caller, depth < 2);
    assert_eq!(
        context.take_pending_condition(),
        Some(Word::fixnum(i64::from(depth)))
    );
    assert_eq!(context.take_pending(), Some(ObjectError::Layout));
}

fn callback(thread: NonNull<Thread>, depth: u8) {
    let result = ncl_sys::with_native_context(thread, |invocation: &mut Invocation<'_>| {
        let context = &mut *invocation.context;
        let state = context.evaluator_access::<State>()?;
        state.calls.set(state.calls.get() + 1);
        if depth > 0 {
            enter(context, depth - 1);
        }
        context.set_pending_condition(Word::fixnum(i64::from(depth)));
        context.set_pending(ObjectError::Layout);
        Some(())
    });
    assert_eq!(result, Some(Some(())));
    assert!(ncl_sys::with_native_context(thread, |_: &mut Invocation<'_>| ()).is_some());
}

#[test]
fn nested_reentry_restores_access_and_native_context() {
    let mut context = ThreadContext::new();
    let outer = Rc::new(State {
        calls: Cell::new(0),
    });
    let inner = Rc::new(State {
        calls: Cell::new(0),
    });
    assert!(
        context
            .replace_evaluator_access(Some(Rc::clone(&outer)))
            .is_none()
    );
    let previous = context.replace_evaluator_access(Some(Rc::clone(&inner)));
    enter(&mut context, 2);
    assert_eq!(inner.calls.get(), 3);
    assert_eq!(outer.calls.get(), 0);
    let thread = context.thread_access().as_non_null();
    assert!(ncl_sys::with_native_context(thread, |_: &mut Invocation<'_>| ()).is_none());
    context.restore_evaluator_access(previous);
    assert!(
        context
            .evaluator_access::<State>()
            .is_some_and(|state| Rc::ptr_eq(&state, &outer))
    );
}
