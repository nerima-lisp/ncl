//! Reads and writes of the words of heap objects.

use ncl_object::{ThreadContext, Word};

/// The words of one header object, as an entry sees them.
pub(super) struct Words<'a> {
    pub(super) widetag: u8,
    payload: &'a [u64],
}

impl<'a> Words<'a> {
    pub(super) const fn new(widetag: u8, payload: &'a [u64]) -> Self {
        Self { widetag, payload }
    }

    pub(super) fn word(&self, slot: usize) -> Option<Word> {
        self.payload.get(slot).copied().map(Word::from_bits)
    }

    /// The first `N` words, the next `M` words, both counted from `slot`.
    pub(super) fn split<const N: usize, const M: usize>(
        &self,
        slot: usize,
    ) -> Option<([Word; N], [Word; M])> {
        let (first, rest) = self.payload.get(slot..)?.split_first_chunk::<N>()?;
        let next = rest.first_chunk::<M>()?;
        Some((first.map(Word::from_bits), next.map(Word::from_bits)))
    }

    /// The word at `slot` as a non-negative integer.
    pub(super) fn index(&self, slot: usize) -> Option<usize> {
        index(self.word(slot)?)
    }
}

/// `word` as a non-negative integer.
pub(super) fn index(word: Word) -> Option<usize> {
    usize::try_from(word.as_fixnum()?).ok()
}

/// Answer `look` from the words of `object`. `None` when `object` has no header.
/// `look` runs under the heap lock and must not use the heap.
pub(super) fn read<T>(
    context: &mut ThreadContext,
    object: Word,
    look: impl FnOnce(&Words<'_>) -> Option<T>,
) -> Option<T> {
    let here = |_: &Words<'_>| Some((object, ()));
    read_followed(context, object, here, |(), words| look(words))
}

/// As `read`, but `look` sees the object that `follow` names from the words of
/// `object`, with what `follow` found. Both run under one heap lock.
pub(super) fn read_followed<R, T>(
    context: &mut ThreadContext,
    object: Word,
    follow: impl FnOnce(&Words<'_>) -> Option<(Word, R)>,
    look: impl FnOnce(R, &Words<'_>) -> Option<T>,
) -> Option<T> {
    context.thread_access().read_followed(
        object,
        |widetag, payload| follow(&Words::new(widetag, payload)),
        |found, widetag, payload| look(found, &Words::new(widetag, payload)),
    )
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
    let here = |_: &Words<'_>| Some((object, ()));
    write_followed(context, object, value, here, |(), words| choose(words))
}

/// As `write`, but into the object that `follow` names from the words of
/// `object`. Both closures run under one heap lock.
pub(super) fn write_followed<R>(
    context: &mut ThreadContext,
    object: Word,
    value: Word,
    follow: impl FnOnce(&Words<'_>) -> Option<(Word, R)>,
    choose: impl FnOnce(R, &Words<'_>) -> Option<usize>,
) -> Option<()> {
    context.thread_access().store_followed(
        object,
        value,
        |widetag, payload| follow(&Words::new(widetag, payload)),
        |found, widetag, payload| choose(found, &Words::new(widetag, payload)),
    )
}
