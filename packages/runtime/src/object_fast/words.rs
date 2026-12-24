//! Reads and writes of the words of a heap object.

use ncl_object::{ThreadContext, Word, object_widetag};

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
pub(super) fn read<T>(
    context: &mut ThreadContext,
    object: Word,
    look: impl FnOnce(&Words<'_>) -> Option<T>,
) -> Option<T> {
    let widetag = object_widetag(context, object)?;
    let access = context.thread_access();
    let payload = |slot| access.read_object_word(object, slot);
    look(&Words {
        widetag,
        payload: &payload,
    })
}

/// Store `value` in the payload slot `choose` picks, and record the store for
/// the collector. `None` when nothing was stored.
pub(super) fn write(
    context: &mut ThreadContext,
    object: Word,
    value: Word,
    choose: impl FnOnce(&Words<'_>) -> Option<usize>,
) -> Option<()> {
    let slot = read(context, object, choose)?;
    let mut access = context.thread_access();
    access.write_object_word(object, slot, value).then(|| {
        access.write_barrier(object, slot);
    })
}
