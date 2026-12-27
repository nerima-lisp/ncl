//! Reproduction of overlapping evaluator and context borrows.

use ncl_object::{ThreadContext, Word};
use std::ptr::NonNull;

struct Runtime {
    context: ThreadContext,
}

fn invoke(context: &mut ThreadContext, runtime: NonNull<()>) {
    ncl_sys::with_opaque_mut(runtime, |runtime: &mut Runtime| {
        runtime.context.set_pending_condition(Word::fixnum(1));
    });
    assert_eq!(context.take_pending_condition(), Some(Word::fixnum(1)));
}

#[test]
fn runtime_and_context_overlap() {
    let mut runtime = Runtime {
        context: ThreadContext::new(),
    };
    let pointer = NonNull::from(&mut runtime).cast();
    invoke(&mut runtime.context, pointer);
}
