//! Code whose lifetime the heap manages.

use super::Heap;
use crate::{CodePtr, Thread, Word};
use std::sync::atomic::Ordering;

impl Heap {
    /// Hand published code to the heap; it is released once `owner` dies.
    pub fn manage_code(&self, code: CodePtr, owner: Word) {
        self.lock_state().managed_code.insert(code, owner);
    }
    /// Whether enough code was handed over to warrant a full collection.
    pub fn code_collection_due(&self) -> bool {
        self.lock_state().managed_code.collection_due()
    }
    #[cfg(feature = "test-support")]
    pub(crate) fn managed_code_count_for_test(&self) -> usize {
        self.lock_state().managed_code.len()
    }
    /// The `CODE` object owning the range that contains `pc`.
    pub fn code_owner(&self, pc: usize) -> Option<Word> {
        self.lock_state().managed_code.owner(pc)
    }
    /// Run before `thread` resumes Lisp code: released addresses can be reused,
    /// so its pipeline must not keep instructions fetched from them earlier.
    pub(crate) fn synchronize_retired_code(&self, thread: &mut Thread) {
        let epoch = self.code_retire_epoch.load(Ordering::Acquire);
        if thread.code_epoch != epoch {
            crate::code::serialize_instruction_stream();
            thread.code_epoch = epoch;
        }
    }
}
