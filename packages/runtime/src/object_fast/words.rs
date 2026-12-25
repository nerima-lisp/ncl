//! Reads and writes of the words of a heap object.

use ncl_object::{ThreadContext, Word};

/// The words of one header object, as an entry sees them.
pub(super) struct Words<'a> {
    pub(super) widetag: u8,
    payload: &'a dyn Fn(usize) -> Option<Word>,
}

#[cfg(test)]
impl<'a> Words<'a> {
    pub(super) fn new(widetag: u8, payload: &'a dyn Fn(usize) -> Option<Word>) -> Self {
        Self { widetag, payload }
    }
}

impl Words<'_> {
    pub(super) fn word(&self, slot: usize) -> Option<Word> {
        (self.payload)(slot)
    }

    /// The word at `slot` as a non-negative integer.
    pub(super) fn index(&self, slot: usize) -> Option<usize> {
        usize::try_from(self.word(slot)?.as_fixnum()?).ok()
    }
}

/// Answer `look` from the words of `object`. `None` when `object` has no header.
/// `look` runs under the heap lock and must not use the heap.
pub(super) fn read<T>(
    context: &mut ThreadContext,
    object: Word,
    look: impl FnOnce(&Words<'_>) -> Option<T>,
) -> Option<T> {
    context
        .thread_access()
        .with_object_words(object, |widetag, payload| look(&Words { widetag, payload }))
        .flatten()
}

/// Store `value` in the payload slot `choose` picks, and record the store for
/// the collector. `None` when nothing was stored. `choose` runs under the heap
/// lock and must not use the heap.
pub(super) fn write(
    context: &mut ThreadContext,
    object: Word,
    value: Word,
    choose: impl FnOnce(&Words<'_>) -> Option<usize>,
) -> Option<()> {
    context
        .thread_access()
        .store_chosen_object_word(object, value, |widetag, payload| {
            choose(&Words { widetag, payload })
        })
}
