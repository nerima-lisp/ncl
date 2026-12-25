use super::{CARD_SIZE, Heap, State, Word};

impl Heap {
    pub(crate) fn barrier(&self, object: Word, slot: usize) {
        let mut state = self.lock_state();
        if let Some(index) = self.find_for_mutator(&mut state, object) {
            Self::mark_card(&mut state, index, slot);
        }
    }
    pub(super) fn mark_card(state: &mut State, index: usize, slot: usize) {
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
