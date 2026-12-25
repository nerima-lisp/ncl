use super::{CARD_SIZE, Heap, State, Word};
use core::ops::Range;

const CARD_WORDS: usize = CARD_SIZE / core::mem::size_of::<Word>();

impl Heap {
    pub(crate) fn barrier(&self, object: Word, slot: usize) {
        let mut state = self.lock_state();
        if let Some(index) = self.find_for_mutator(&mut state, object) {
            Self::mark_card(&mut state, index, slot);
        }
    }

    /// Mark every card that `slots` touch.
    pub(super) fn mark_cards(state: &mut State, index: usize, slots: Range<usize>) {
        let last = slots.clone().next_back();
        for slot in slots.step_by(CARD_WORDS).chain(last) {
            Self::mark_card(state, index, slot);
        }
    }

    fn mark_card(state: &mut State, index: usize, slot: usize) {
        if let Some(entry) = state.objects.get(index)
            && entry.generation > 0
            && slot < entry.words.len()
            && let Some(address) = slot
                .checked_mul(8)
                .and_then(|offset| entry.start.checked_add(offset))
        {
            state.dirty_cards.insert((index, address / CARD_SIZE));
        }
    }
}
