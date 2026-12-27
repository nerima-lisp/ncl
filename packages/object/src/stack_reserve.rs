//! How long the handler reserve of an exhausted control stack stays in use.
//!
//! The limit is lowered when the exhaustion is signaled and stays low until the
//! exit that the handler takes ends, because the cleanups on the way run at the
//! depth where the stack ran out.

use crate::nonlocal::DynamicFrame;
use crate::{ObjectError, ThreadContext};

/// Fail a Rust recursion that has grown below `limit`.
///
/// # Errors
/// Returns [`ncl_sys::StorageCondition::ControlStackExhausted`] below the limit.
pub fn check_stack_limit(limit: usize) -> Result<(), ObjectError> {
    if ncl_sys::Thread::stack_is_below(limit) {
        return Err(ObjectError::Storage(
            ncl_sys::StorageCondition::ControlStackExhausted,
        ));
    }
    Ok(())
}

/// The dynamic frames at the time of the signal.
#[derive(Clone, Copy, Debug)]
pub struct StackReserve {
    depth: usize,
    cleanups: usize,
    spent: bool,
}

impl ThreadContext {
    /// The lowest stack address a recursion may reach, or zero when unchecked.
    #[must_use]
    pub fn stack_limit(&self) -> usize {
        self.thread.stack_limit()
    }

    /// Fail a Rust recursion that has grown below the stack limit.
    ///
    /// # Errors
    /// Returns [`ncl_sys::StorageCondition::ControlStackExhausted`] below it.
    pub fn check_control_stack(&self) -> Result<(), ObjectError> {
        check_stack_limit(self.stack_limit())
    }

    /// Lower the stack limit. When it is already low the reserve is spent and
    /// this reports `false`.
    pub fn enter_stack_reserve(&mut self) -> bool {
        if let Some(reserve) = &mut self.stack_reserve {
            reserve.spent = true;
            return false;
        }
        self.stack_reserve = Some(StackReserve {
            depth: self.frames.len(),
            cleanups: self.suspended_exits(),
            spent: false,
        });
        self.thread.lower_stack_limit();
        true
    }

    /// Whether a second exhaustion is on its way to the top level, where no
    /// handler is offered anything until the reserve is released.
    #[must_use]
    pub fn handlers_are_spent(&self) -> bool {
        self.stack_reserve.is_some_and(|reserve| reserve.spent)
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
        !reserve.spent && self.suspended_exits() <= reserve.cleanups
    }

    fn suspended_exits(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| matches!(frame, DynamicFrame::Cleanup { .. }))
            .count()
    }
}
