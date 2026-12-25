//! Copying uses all room before an object stays in place.

use super::super::{Heap, State};
use super::reclaim::{EvacuationPages, allocate_copy};
use crate::heap::LOGICAL_PAGE_SIZE;
use crate::heap_state::PageMetadata;
use crate::{HeapConfig, PageKind, StorageCondition, Thread, TypeTag, Word};
use std::cell::Cell;

const RECORD: TypeTag = TypeTag { widetag: 0x55 };
const PAGE_WORDS: usize = LOGICAL_PAGE_SIZE / 8;

fn heap_of(pages: usize) -> Heap {
    Heap::new(HeapConfig {
        dynamic_space_size: pages * LOGICAL_PAGE_SIZE,
        ..HeapConfig::default()
    })
}

/// Make `page` an old page that an earlier collection filled up to `room` words.
fn leave_room(state: &mut State, page: usize, kind: PageKind, room: usize) {
    let range = state.page_range.as_mut();
    assert_eq!(range.map(|range| range.commit_page(page)), Some(Ok(())));
    let metadata = &mut state.pages[page];
    metadata.kind = Some(kind);
    metadata.generation = 2;
    metadata.evacuation = true;
    metadata.used_bytes = LOGICAL_PAGE_SIZE - room * 8;
}

#[test]
fn copies_fill_the_room_of_closed_pages_once_no_page_is_free() {
    let heap = heap_of(5);
    let mut state = heap.lock_state();
    leave_room(&mut state, 0, PageKind::HeaderObject, 10);
    leave_room(&mut state, 1, PageKind::HeaderObject, 30);
    leave_room(&mut state, 2, PageKind::HeaderObject, 20);
    leave_room(&mut state, 3, PageKind::Cons, 40);
    let mut evacuation = EvacuationPages::resume(&state.pages);
    let source = vec![0; PAGE_WORDS];
    let mut copy = |words| {
        allocate_copy(
            &mut state,
            &mut evacuation,
            PageKind::HeaderObject,
            2,
            source.as_ptr(),
            words,
        )
        .map(|(_, _, page, _)| page)
    };

    assert_eq!(copy(25), Some(1));
    assert_eq!(copy(PAGE_WORDS - 15), Some(4), "a free page comes first");
    assert_eq!(copy(18), Some(2));
    assert_eq!(copy(21), None);
    assert_eq!(copy(12), Some(4));
    assert_eq!(copy(11), None);
    assert_eq!(copy(10), Some(0));
    assert_eq!(copy(5), Some(1));
    assert_eq!(copy(3), Some(4));
    assert_eq!(copy(2), Some(2));
    assert_eq!(copy(1), None);
    drop(state);
}

/// Fill `slots` with records of `words` words that hold their own index.
fn records(
    heap: &Heap,
    thread: &mut Thread,
    slots: &[Cell<Word>],
    words: usize,
) -> Result<(), StorageCondition> {
    for (slot, value) in slots.iter().zip(0..) {
        let record = heap.alloc(thread, RECORD, words - 1)?;
        assert!(heap.write_word(record, 0, Word::fixnum(value)));
        slot.set(record);
    }
    Ok(())
}

fn free_pages(heap: &Heap) -> usize {
    let state = heap.lock_state();
    state.pages.iter().filter(|page| page.is_free()).count()
}

#[test]
fn one_collection_of_a_full_heap_frees_the_pages_that_fit_elsewhere() -> Result<(), StorageCondition>
{
    let heap = heap_of(8);
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let slots = [const { Cell::new(Word::NIL) }; 10];
    let tokens = slots.each_ref().map(|slot| thread.push_root_cell(slot));
    let (old, young) = slots.split_at(8);

    // Four records of 1,000 words leave a page 96 words of room.
    records(&heap, &mut thread, old, 1_000)?;
    assert_eq!(heap.collect(false), Ok(()));
    assert_eq!(heap.collect(false), Ok(()));
    records(&heap, &mut thread, young, 64)?;
    assert_eq!(heap.collect(false), Ok(()));
    for _ in 0..free_pages(&heap) {
        heap.alloc_large(&mut thread, RECORD, PAGE_WORDS - 1)?;
    }
    assert_eq!(free_pages(&heap), 0);

    assert_eq!(heap.collect(false), Ok(()));

    assert_eq!(free_pages(&heap), 1);
    for (slot, value) in old.iter().zip(0..).chain(young.iter().zip(0..)) {
        assert_eq!(heap.read_word(slot.get(), 1), Some(Word::fixnum(value)));
    }
    for token in tokens.into_iter().rev() {
        assert!(thread.pop_root(token));
    }
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn nothing_is_copied_without_a_page_that_can_hold_it() {
    let heap = heap_of(4);
    let mut state = heap.lock_state();
    leave_room(&mut state, 0, PageKind::Cons, 40);
    let mut evacuation = EvacuationPages::resume(&state.pages);
    let source = [0; 2];
    let mut copy = |state: &mut State, kind, generation, words| {
        let source = source.as_ptr();
        allocate_copy(state, &mut evacuation, kind, generation, source, words)
            .map(|(_, _, page, _)| page)
    };

    for (kind, generation, words) in [
        (PageKind::HeaderObject, 2, 0),
        (PageKind::HeaderObject, 2, PAGE_WORDS),
        (PageKind::HeaderObject, 2, usize::MAX),
        (PageKind::HeaderObject, 0, 2),
        (PageKind::Large, 2, 2),
    ] {
        assert_eq!(copy(&mut state, kind, generation, words), None);
    }

    let range = state.page_range.take();
    assert_eq!(copy(&mut state, PageKind::Cons, 2, 2), None);
    assert_eq!(copy(&mut state, PageKind::HeaderObject, 2, 2), None);
    state.page_range = range;
    assert!(state.pages.iter().skip(1).all(PageMetadata::is_free));

    for page in state.pages.iter_mut().skip(1) {
        page.kind = Some(PageKind::Static);
    }
    state.pages.push(PageMetadata::default());
    assert_eq!(copy(&mut state, PageKind::HeaderObject, 2, 2), None);
    assert!(state.pages.last().is_some_and(PageMetadata::is_free));
    assert_eq!(copy(&mut state, PageKind::Cons, 2, 2), Some(0));
    drop(state);
}
