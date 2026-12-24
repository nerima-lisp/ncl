//! Reuse of frame slots whose values are dead.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

use ncl_ir::Ty;

use super::LiveInterval;

/// Hands out spill slots to intervals taken in the order of their starts.
///
/// A slot holds either `Word` values or values of the other types for the
/// whole function. A call without a safepoint map of its own is scanned through
/// an earlier map, which may name a slot that has changed hands since.
#[derive(Default)]
pub(super) struct SpillSlots {
    /// Slots in use, by the last position of their value.
    busy: BinaryHeap<Reverse<(u32, u32, bool)>>,
    free_words: BTreeSet<u32>,
    free_others: BTreeSet<u32>,
    count: u32,
}

impl SpillSlots {
    /// Takes the lowest free slot of the interval's kind, or a new one.
    pub(super) fn assign(&mut self, interval: &LiveInterval) -> u32 {
        while let Some(&Reverse((end, slot, is_word))) = self.busy.peek()
            && end < interval.start
        {
            self.busy.pop();
            self.free(is_word).insert(slot);
        }
        let is_word = interval.ty == Ty::Word;
        let slot = self.free(is_word).pop_first().unwrap_or(self.count);
        if slot == self.count {
            self.count = self.count.saturating_add(1);
        }
        self.busy.push(Reverse((interval.end, slot, is_word)));
        slot
    }

    /// The number of slots the frame needs.
    pub(super) const fn count(&self) -> u32 {
        self.count
    }

    const fn free(&mut self, is_word: bool) -> &mut BTreeSet<u32> {
        if is_word {
            &mut self.free_words
        } else {
            &mut self.free_others
        }
    }
}
