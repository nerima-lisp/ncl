//! What a collection does with emptied pages and with words to moved objects.

use super::super::{Heap, State};
use super::live_set::LiveSet;
use super::reclaim::reclaim_empty_pages;
use crate::heap::{LOGICAL_PAGE_SIZE, PageError, PageRange};
use crate::{HeapConfig, StorageCondition, Thread, TypeTag, Word};

const RECORD: TypeTag = TypeTag { widetag: 0x55 };
const PAGE_WORDS: usize = LOGICAL_PAGE_SIZE / 8;

/// Reclaim through one closure type: the coverage summary counts the best single
/// instance of a generic function.
fn reclaim(
    state: &mut State,
    decommit_group: &mut dyn FnMut(&mut PageRange, usize) -> Result<(), PageError>,
) -> Result<(), PageError> {
    reclaim_empty_pages(state, decommit_group)
}

fn record_of(state: &State, object: Word) -> usize {
    Heap::find_raw(state, object).unwrap_or(usize::MAX)
}

fn page_of(state: &State, object: Word) -> usize {
    state.page_index(object.address()).unwrap_or(usize::MAX)
}

#[test]
fn only_pages_without_live_objects_become_free() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let kept = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let neighbour = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let mut large = || heap.alloc_large(&mut thread, RECORD, 2 * PAGE_WORDS - 1);
    let (live, dead, moved, stray) = (large()?, large()?, large()?, large()?);

    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let [
        kept_index,
        neighbour_index,
        dead_index,
        moved_index,
        stray_index,
    ] = [kept, neighbour, dead, moved, stray].map(|object| record_of(&state, object));
    let live_index = record_of(&state, live);
    let [kept_page, live_page, dead_page, moved_page] =
        [kept, live, dead, moved].map(|object| page_of(&state, object));
    for index in [neighbour_index, dead_index, moved_index, stray_index] {
        state.objects[index].alive = false;
    }
    state.objects[moved_index].forwarded_to = Some(live_index);
    state.objects[stray_index].start = 0;

    let failed = reclaim(&mut state, &mut |_, _| Err(PageError::AdviceFailed));
    assert_eq!(failed, Err(PageError::AdviceFailed));
    assert!(!state.objects[dead_index].words.is_empty());

    let range = state.page_range.take();
    let without_range = reclaim(&mut state, &mut |_, _| Err(PageError::AdviceFailed));
    assert_eq!(without_range, Ok(()));
    state.page_range = range;
    assert!(!state.pages[dead_page].is_free());

    assert_eq!(reclaim(&mut state, &mut |_, _| Ok(())), Ok(()));

    assert!(!state.pages[kept_page].is_free());
    let starts = state.pages[kept_page].object_starts.iter();
    assert_eq!(
        starts.map(|(_, index)| *index).collect::<Vec<_>>(),
        [kept_index]
    );
    assert_eq!(state.pages[live_page].extent_owner, Some(live_index));
    assert!(state.pages[dead_page].is_free());
    assert!(state.pages[dead_page].object_starts.is_empty());
    assert!(state.pages[moved_page].is_free());
    assert_eq!(Heap::find(&state, moved), Some(live_index));
    assert!(state.objects[dead_index].words.is_empty());
    assert!(!state.objects[live_index].words.is_empty());
    assert!(
        !state.objects[stray_index].words.is_empty(),
        "a record outside the range is in no emptied group"
    );
    drop(state);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_word_is_relocated_only_through_the_record_of_a_copy() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let object = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let copy = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let (from, to) = (record_of(&state, object), record_of(&state, copy));
    let live = LiveSet::new(to);
    let relocated = |state: &State, word| Heap::relocated_address(state, &live, word);

    assert_eq!(relocated(&state, Word::fixnum(1)), None);
    assert_eq!(relocated(&state, object), None, "not moved");
    state.objects[from].forwarded_to = Some(usize::MAX);
    assert_eq!(relocated(&state, object), None, "no such record");
    state.objects[from].forwarded_to = Some(to);
    assert_eq!(relocated(&state, object), Some(copy.address()));
    state.objects[from].start += 16;
    assert_eq!(relocated(&state, object), None, "before the object");
    state.objects[from].start -= 16;
    state.objects[from].forwarded_to = None;
    drop(state);
    heap.unregister_thread(&thread);
    Ok(())
}
