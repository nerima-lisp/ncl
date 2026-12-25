use super::collect::LiveSet;
use super::{Heap, State, Word};

impl Heap {
    pub(super) fn relocated_address(state: &State, live: &LiveSet, value: Word) -> Option<usize> {
        let object = state.objects.get(Self::find_raw(state, value)?)?;
        let copy = state.objects.get(live.copy_of(object)?)?;
        copy.start
            .checked_add(value.address().checked_sub(object.start)?)
    }
    pub(super) const fn relocated_word(value: Word, address: usize) -> Word {
        let function_pointer_tag = Word::pointer(0, crate::LowTag::Function).lowtag();
        Word::pointer(
            address,
            if value.is_list() {
                crate::LowTag::List
            } else if value.lowtag() == function_pointer_tag {
                crate::LowTag::Function
            } else {
                crate::LowTag::OtherPointer
            },
        )
    }
}
