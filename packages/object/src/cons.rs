use crate::{ObjectError, ThreadContext};
use ncl_sys::{StorageCondition, Word};

/// Detect a repeated cons while walking a cdr spine without invoking Lisp or GC.
#[derive(Debug)]
pub struct CdrCycle {
    checkpoint: Word,
    distance: usize,
    power: usize,
}

impl CdrCycle {
    /// Start at the first cons of a spine.
    #[must_use]
    pub const fn new(first: Word) -> Self {
        Self {
            checkpoint: first,
            distance: 0,
            power: 1,
        }
    }

    /// Advance to the next cdr and report whether it repeats a checkpoint.
    pub fn advance(&mut self, next: Word) -> bool {
        self.distance += 1;
        if next == self.checkpoint {
            return true;
        }
        if self.distance == self.power {
            self.checkpoint = next;
            self.distance = 0;
            self.power = self.power.saturating_mul(2);
        }
        false
    }
}

/// Replace the car of a cons cell.
///
/// # Errors
///
/// Returns [`ObjectError`] when the value is not a mutable cons cell.
pub fn rplaca(ctx: &mut ThreadContext, word: Word, value: Word) -> Result<Word, ObjectError> {
    if !word.is_cons() {
        return Err(ObjectError::TypeError);
    }
    if !ncl_sys::write_cons_word(&mut ctx.thread, word, 0, value) {
        return Err(ObjectError::Storage(StorageCondition::ThreadNotRegistered));
    }
    ncl_sys::write_barrier(ctx.thread.pointer(), word, 0);
    Ok(word)
}

/// Replace the cdr of a cons cell.
///
/// # Errors
///
/// Returns [`ObjectError`] when the value is not a mutable cons cell.
pub fn rplacd(ctx: &mut ThreadContext, word: Word, value: Word) -> Result<Word, ObjectError> {
    if !word.is_cons() {
        return Err(ObjectError::TypeError);
    }
    if !ncl_sys::write_cons_word(&mut ctx.thread, word, 1, value) {
        return Err(ObjectError::Storage(StorageCondition::ThreadNotRegistered));
    }
    ncl_sys::write_barrier(ctx.thread.pointer(), word, 1);
    Ok(word)
}
