use crate::{Runtime, ThreadContext};

/// State borrowed by callbacks during a native invocation.
#[derive(Debug)]
pub struct NativeInvocation<'a> {
    /// Runtime services available to the callback.
    pub object: &'a Runtime,
    /// Context reborrowed by the callback.
    pub context: &'a mut ThreadContext,
}
