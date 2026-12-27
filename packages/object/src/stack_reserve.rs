//! How long the handler reserve of an exhausted control stack stays in use.
//!
//! The limit is lowered when the exhaustion is signaled and stays low until the
//! exit that the handler takes ends, because the cleanups on the way run at the
//! depth where the stack ran out.

use crate::ThreadContext;
use crate::nonlocal::DynamicFrame;

/// The dynamic frames at the time of the signal.
#[derive(Clone, Copy, Debug)]
pub struct StackReserve {
    depth: usize,
    cleanups: usize,
}

impl ThreadContext {
    /// Lower the stack limit, or report `false` when it is already low.
    pub fn enter_stack_reserve(&mut self) -> bool {
        if self.stack_reserve.is_some() {
            return false;
        }
        self.stack_reserve = Some(StackReserve {
            depth: self.frames.len(),
            cleanups: self.suspended_exits(),
        });
        self.thread.lower_stack_limit();
        true
    }

    /// Restore the stack limit where no frame of the exhausted stack is left.
    pub const fn release_stack_reserve(&mut self) {
        self.stack_reserve = None;
        self.thread.restore_stack_limit();
    }

    /// Drop the exits that cleanups suspended above `depth`, for a boundary that
    /// passes the pending exit on instead of ending it.
    pub fn discard_suspended_exits(&mut self, depth: usize) {
        while self.frames.len() > depth
            && matches!(self.frames.last(), Some(DynamicFrame::Cleanup { .. }))
        {
            drop(self.pop_frame());
        }
    }

    /// A `catch` took the exit. It ends the exhaustion when the `catch` was
    /// established before the signal and no cleanup on the way is still running.
    pub(crate) fn release_stack_reserve_at_catch(&mut self) {
        if self
            .stack_reserve
            .is_some_and(|reserve| self.frames.len() < reserve.depth && self.settled(reserve))
        {
            self.release_stack_reserve();
        }
    }

    /// Rust ended the exit at a boundary entered with `depth` dynamic frames.
    pub(crate) fn release_stack_reserve_at_boundary(&mut self, depth: usize) {
        if self
            .stack_reserve
            .is_some_and(|reserve| depth <= reserve.depth && self.settled(reserve))
        {
            self.release_stack_reserve();
        }
    }

    fn settled(&self, reserve: StackReserve) -> bool {
        self.suspended_exits() <= reserve.cleanups
    }

    fn suspended_exits(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| matches!(frame, DynamicFrame::Cleanup { .. }))
            .count()
    }
}
