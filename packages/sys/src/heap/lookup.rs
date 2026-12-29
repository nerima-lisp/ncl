use super::{Heap, LOGICAL_PAGE_SIZE, PageKind, State, WIDETAG_MASK, Word};
use std::sync::atomic::Ordering;

const CLOSURE_WIDETAG: u8 = 9;
pub(super) const SIMPLE_FUN_WIDETAG: u8 = 8;

impl Heap {
    pub(crate) fn read_cdr_car(&self, object: Word) -> Option<(Word, Option<Word>)> {
        let mut state = self.lock_state();
        let index = self.find_for_mutator(&mut state, object)?;
        let next = Word::from_bits(*state.objects.get(index)?.words.get(1)?);
        let value = if next == Word::NIL {
            Some(Word::NIL)
        } else if next.is_cons() {
            self.find_for_mutator(&mut state, next)
                .and_then(|index| state.objects.get(index))
                .and_then(|object| object.words.first())
                .copied()
                .map(Word::from_bits)
        } else {
            None
        };
        drop(state);
        Some((next, value))
    }

    /// Resolve a heap word through forwarding for registry lookups.
    #[must_use]
    pub fn forwarded_word(&self, value: Word) -> Option<Word> {
        let mut state = self.lock_state();
        let index = Self::find_raw_with_pending(self, &mut state, value)?;
        let index = Self::follow_forwarding(&state, index)?;
        let object = state.objects.get(index)?;
        let lowtag = value.lowtag();
        let tag = if lowtag == Word::pointer(0, crate::LowTag::List).lowtag() {
            crate::LowTag::List
        } else if lowtag == Word::pointer(0, crate::LowTag::Function).lowtag() {
            crate::LowTag::Function
        } else if lowtag == Word::pointer(0, crate::LowTag::Instance).lowtag() {
            crate::LowTag::Instance
        } else if lowtag == Word::pointer(0, crate::LowTag::OtherPointer).lowtag() {
            crate::LowTag::OtherPointer
        } else {
            return None;
        };
        let address = object.start;
        drop(state);
        Some(Word::pointer(address, tag))
    }

    /// Run `look` on the header widetag and payload words of `object` under one
    /// acquisition of the heap lock. `look` must not use the heap.
    pub(crate) fn with_words<T>(
        &self,
        object: Word,
        look: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> T,
    ) -> Option<T> {
        let mut state = self.lock_state();
        let index = self.find_for_mutator(&mut state, object)?;
        let seen = Self::look_at(&state, index, look);
        drop(state);
        seen
    }

    /// Store `value` in the payload slot `choose` picks and record the store for
    /// the collector, under one acquisition of the heap lock. `choose` must not
    /// use the heap.
    pub(crate) fn store_chosen_word(
        &self,
        object: Word,
        value: Word,
        choose: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> Option<usize>,
    ) -> Option<()> {
        self.store_chosen_words(object, core::iter::once(value), choose)
    }

    /// Store `values` in consecutive payload slots from the one `choose` picks
    /// and record every store for the collector, under one acquisition of the
    /// heap lock. Nothing is stored unless every value has a slot. Neither
    /// `values` nor `choose` may use the heap.
    pub(crate) fn store_chosen_words(
        &self,
        object: Word,
        values: impl ExactSizeIterator<Item = Word>,
        choose: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> Option<usize>,
    ) -> Option<()> {
        let mut state = self.lock_state();
        let index = self.find_for_mutator(&mut state, object)?;
        let first = Self::look_at(&state, index, choose)??;
        let end = first.checked_add(values.len())?;
        let targets = state
            .objects
            .get_mut(index)?
            .words
            .get_mut(1..)?
            .get_mut(first..end)?;
        for (target, value) in targets.iter_mut().zip(values) {
            *target = value.bits();
        }
        Self::mark_cards(&mut state, index, first..end);
        drop(state);
        Some(())
    }

    /// Read a word that `object` holds or leads to, under one acquisition of the
    /// heap lock. `follow` sees the widetag and payload words of `object` and
    /// names the header object to read, which may be `object` itself; `look`
    /// sees that one. Neither may use the heap.
    pub(crate) fn read_followed<R, T>(
        &self,
        object: Word,
        follow: impl FnOnce(u8, &[u64]) -> Option<(Word, R)>,
        look: impl FnOnce(R, u8, &[u64]) -> Option<T>,
    ) -> Option<T> {
        let mut state = self.lock_state();
        let (index, found) = self.follow(&mut state, object, follow)?;
        let (widetag, payload) = Self::header_object(&state, index)?;
        let seen = look(found, widetag, payload);
        drop(state);
        seen
    }

    /// Store `value` in a payload slot of an object that `object` is or leads to,
    /// under one acquisition of the heap lock. `follow` names the object as in
    /// `read_followed` and `choose` picks its slot. `None` when nothing was
    /// stored.
    ///
    /// The store is recorded for the collector when `value` refers to a heap
    /// object. The collector neither traces nor moves any other word, so an old
    /// object need not be remembered for one.
    pub(crate) fn store_followed<R>(
        &self,
        object: Word,
        value: Word,
        follow: impl FnOnce(u8, &[u64]) -> Option<(Word, R)>,
        choose: impl FnOnce(R, u8, &[u64]) -> Option<usize>,
    ) -> Option<()> {
        let mut state = self.lock_state();
        let (index, found) = self.follow(&mut state, object, follow)?;
        let (widetag, payload) = Self::header_object(&state, index)?;
        let slot = choose(found, widetag, payload)?;
        let words = &mut state.objects.get_mut(index)?.words;
        *words.get_mut(1..)?.get_mut(slot)? = value.bits();
        if Self::is_heap_pointer(value) {
            Self::mark_cards(&mut state, index, slot..slot.checked_add(1)?);
        }
        drop(state);
        Some(())
    }

    fn follow<R>(
        &self,
        state: &mut State,
        object: Word,
        follow: impl FnOnce(u8, &[u64]) -> Option<(Word, R)>,
    ) -> Option<(usize, R)> {
        let index = self.find_followed(state, object)?;
        let (widetag, payload) = Self::header_object(state, index)?;
        let (target, found) = follow(widetag, payload)?;
        let index = if target == object {
            index
        } else {
            self.find_followed(state, target)?
        };
        Some((index, found))
    }

    /// As `find_for_mutator`, with a shorter way to an object that starts a page.
    pub(super) fn find_followed(&self, state: &mut State, value: Word) -> Option<usize> {
        let first = Self::find_first_on_page(state, value);
        first.or_else(|| self.find_for_mutator(state, value))
    }

    /// The live, unmoved header object at `value` when it starts its page, as
    /// every large object does. Its index needs no rank in the page's bitmap.
    pub(super) fn find_first_on_page(state: &State, value: Word) -> Option<usize> {
        if value.lowtag() != Word::pointer(0, crate::LowTag::OtherPointer).lowtag() {
            return None;
        }
        let base = state.page_range.as_ref()?.base_address();
        let offset = value.address().checked_sub(base)?;
        if !offset.is_multiple_of(LOGICAL_PAGE_SIZE) {
            return None;
        }
        let page = state.pages.get(offset / LOGICAL_PAGE_SIZE)?;
        let &(start, index) = page.object_starts.first()?;
        let object = state.objects.get(index)?;
        (start == 0 && object.alive && object.forwarded_to.is_none()).then_some(index)
    }

    /// The widetag and payload words of the header object at `index`.
    fn header_object(state: &State, index: usize) -> Option<(u8, &[u64])> {
        let entry = state.objects.get(index)?;
        if entry.kind == PageKind::Cons {
            return None;
        }
        let (header, payload) = entry.words.split_first()?;
        let widetag = u8::try_from(header & WIDETAG_MASK).unwrap_or(0);
        Some((widetag, payload))
    }

    fn look_at<T>(
        state: &State,
        index: usize,
        look: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> T,
    ) -> Option<T> {
        let entry = state.objects.get(index)?;
        let header = (entry.kind != PageKind::Cons).then(|| entry.words.first().copied())??;
        let widetag = u8::try_from(header & WIDETAG_MASK).unwrap_or(0);
        let payload = |slot: usize| {
            let bits = entry.words.get(slot.checked_add(1)?)?;
            Some(Word::from_bits(*bits))
        };
        Some(look(widetag, &payload))
    }

    pub(super) fn find_raw(state: &State, value: Word) -> Option<usize> {
        let function_pointer_tag = Word::pointer(0, crate::LowTag::Function).lowtag();
        let is_function_pointer = value.lowtag() == function_pointer_tag;
        if !Self::is_heap_pointer(value) {
            return None;
        }
        let address = value.address();
        let index = state.object_index_at(address)?;
        let object = state.objects.get(index)?;
        if is_function_pointer
            && (object.kind != PageKind::HeaderObject
                || !matches!(object.widetag, SIMPLE_FUN_WIDETAG | CLOSURE_WIDETAG))
        {
            return None;
        }
        (object.alive || object.forwarded_to.is_some()).then_some(index)
    }

    pub(super) fn find(state: &State, value: Word) -> Option<usize> {
        Self::follow_forwarding(state, Self::find_raw(state, value)?)
    }

    const fn is_heap_pointer(value: Word) -> bool {
        let other_pointer_tag = Word::pointer(0, crate::LowTag::OtherPointer).lowtag();
        let function_pointer_tag = Word::pointer(0, crate::LowTag::Function).lowtag();
        value.is_cons()
            || value.lowtag() == other_pointer_tag
            || value.lowtag() == function_pointer_tag
    }

    pub(super) fn find_raw_with_pending(
        heap: &Self,
        state: &mut State,
        value: Word,
    ) -> Option<usize> {
        if let Some(index) = Self::find_raw(state, value) {
            return Some(index);
        }
        if Self::is_heap_pointer(value) && heap.flush_pending_allocation_for(state, value.address())
        {
            Self::find_raw(state, value)
        } else {
            None
        }
    }

    pub(super) fn find_for_mutator(&self, state: &mut State, value: Word) -> Option<usize> {
        let index = Self::find_raw_with_pending(self, state, value)?;
        let object = state.objects.get(index)?;
        if self.strict_forwarding.load(Ordering::Relaxed) && object.forwarded_to.is_some() {
            return None;
        }
        Self::follow_forwarding(state, index)
    }

    fn follow_forwarding(state: &State, mut index: usize) -> Option<usize> {
        for _ in 0..state.objects.len() {
            let object = state.objects.get(index)?;
            if let Some(next) = object.forwarded_to {
                index = next;
            } else {
                return object.alive.then_some(index);
            }
        }
        None
    }

    pub(super) fn find_conservative(state: &State, value: Word) -> Option<usize> {
        let index = Self::find_raw(state, value)?;
        let object = state.objects.get(index)?;
        if !object.alive || object.words.is_empty() {
            return None;
        }
        let kind_matches = if value.is_list() {
            object.kind == PageKind::Cons
        } else if value.lowtag() == Word::pointer(0, crate::LowTag::OtherPointer).lowtag() {
            matches!(object.kind, PageKind::HeaderObject | PageKind::Large)
        } else {
            false
        };
        (kind_matches && value.address() == object.start).then_some(index)
    }
}
