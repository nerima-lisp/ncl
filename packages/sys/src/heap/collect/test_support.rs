use super::super::{Heap, State};
use super::live_set::OLD_GENERATION;
use super::{HASH_TABLE_KV, LiveSet, PageKind, Word};
use crate::heap::scan::Layouts;
use crate::heap_state::PageMetadata;
use std::collections::HashSet;

/// Pair each registered slot with the word it must hold after the collection.
pub(super) fn expected_root_words(
    state: &State,
    live: &LiveSet,
    root_slots: &[*mut Word],
) -> Vec<(*mut Word, Word)> {
    root_slots
        .iter()
        .copied()
        .filter(|root| !root.is_null())
        .map(|root| {
            // SAFETY: registered root slots remain valid through collection.
            let value = unsafe { *root };
            (root, expected_word_after_move(state, live, value))
        })
        .collect()
}

impl Heap {
    /// Count the page groups that hold no object but still have backing.
    pub(crate) fn empty_committed_groups_for_test(&self) -> usize {
        let state = self.lock_state();
        let count = state.page_range.as_ref().map_or(0, |range| {
            (0..range.group_count())
                .filter(|group| range.is_group_committed(*group) == Some(true))
                .filter_map(|group| state.pages.get(range.pages_in_group(group)?))
                .filter(|pages| pages.iter().all(PageMetadata::is_free))
                .count()
        });
        drop(state);
        count
    }
}

/// Check that every old object without a dirty card refers to old objects only,
/// which lets a minor collection skip it. It reads the entries of every weak
/// table in any case, and unused entries may be stale.
pub(super) fn assert_remembered_set_is_complete(state: &State) {
    let layouts = Layouts::of(state);
    let remembered: HashSet<usize> = state.dirty_cards.iter().map(|(index, _)| *index).collect();
    let weak_entries: HashSet<usize> = (0..state.objects.len())
        .filter(|table| Heap::hash_table_weakness(state, *table).is_some())
        .filter_map(|table| state.objects.get(table)?.words.get(HASH_TABLE_KV).copied())
        .filter_map(|entries| Heap::find(state, Word::from_bits(entries)))
        .collect();
    for (index, object) in state.objects.iter().enumerate() {
        if !object.alive
            || object.generation < OLD_GENERATION
            || remembered.contains(&index)
            || weak_entries.contains(&index)
        {
            continue;
        }
        let missed = Heap::young_references(state, &layouts, object).next();
        // check-added-lines: allow(panic) test-only assertions
        assert_eq!(
            missed, None,
            "object {index} with widetag {} refers to a younger object without a dirty card",
            object.widetag
        );
    }
}

pub(super) fn record_root_slot_status(
    heap: &Heap,
    state: &State,
    live: &LiveSet,
    root_slots: &[*mut Word],
    expected_words: &[(*mut Word, Word)],
) {
    let slots_were_forwarded = expected_words.iter().all(|(root, expected)| {
        // SAFETY: snapshotted registered root slots remain valid through collection.
        let actual = unsafe { **root };
        actual == *expected
    });
    let moved_objects = state
        .objects
        .iter()
        .filter(|object| live.copy_of(object).is_some())
        .count();
    heap.moved_objects_last_gc_for_test
        .store(moved_objects, std::sync::atomic::Ordering::Relaxed);
    let slots_are_live = all_root_slots_live(state, root_slots);
    heap.registered_root_slots_live_and_forwarded_for_test
        .store(
            slots_were_forwarded && slots_are_live,
            std::sync::atomic::Ordering::Relaxed,
        );
}

fn all_root_slots_live(state: &State, root_slots: &[*mut Word]) -> bool {
    root_slots
        .iter()
        .copied()
        .filter(|root| !root.is_null())
        .all(|root| {
            // SAFETY: the world is stopped and collection just updated these registered slots.
            let value = unsafe { *root };
            root_value_is_live(state, value)
        })
}

fn expected_word_after_move(state: &State, live: &LiveSet, original: Word) -> Word {
    let tag = if original.is_cons() {
        crate::LowTag::List
    } else if is_other_pointer(original) {
        crate::LowTag::OtherPointer
    } else {
        return original;
    };
    state
        .object_index_at(original.address())
        .and_then(|index| state.objects.get(index))
        .and_then(|object| live.copy_of(object))
        .and_then(|copy| state.objects.get(copy))
        .map_or(original, |copy| Word::pointer(copy.start, tag))
}

fn root_value_is_live(state: &State, value: Word) -> bool {
    if value.is_fixnum()
        || value == Word::NIL
        || value == Word::TRUE
        || value.is_character()
        || value.is_unbound()
    {
        return true;
    }

    let is_list = value.is_list();
    let is_other_pointer = is_other_pointer(value);
    if !is_list && !is_other_pointer {
        return false;
    }
    let Some(index) = state.object_index_at(value.address()) else {
        return false;
    };
    let Some(object) = state.objects.get(index) else {
        return false;
    };
    object.alive
        && object.forwarded_to.is_none()
        && if is_list {
            object.kind == PageKind::Cons
        } else {
            object.kind != PageKind::Cons
        }
}

fn is_other_pointer(value: Word) -> bool {
    value != Word::TRUE && Word::pointer(value.address(), crate::LowTag::OtherPointer) == value
}
