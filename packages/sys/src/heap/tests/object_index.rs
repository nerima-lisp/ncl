use super::*;

#[test]
fn page_object_index_keeps_sorted_starts_and_replaces_duplicates() {
    let heap = Heap::new(HeapConfig::default());
    let mut state = heap.lock_state();
    let base = state.page_range.as_ref().map_or(0, PageRange::base_address);
    for (offset, index) in [(8, 1), (24, 2), (16, 3), (24, 4), (0, 5)] {
        state.pages[0].add_object_start(offset, index);
    }
    assert_eq!(
        state.pages[0].object_starts,
        [(0, 5), (8, 1), (16, 3), (24, 4)]
    );
    for (offset, index) in [(0, 5), (8, 1), (16, 3), (24, 4)] {
        assert_eq!(state.object_index_at(base + offset), Some(index));
    }
    assert_eq!(state.object_index_at(base + 32), None);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "object start offset must be word aligned")]
fn page_object_index_rejects_unaligned_start_offsets() {
    let heap = Heap::new(HeapConfig::default());
    heap.lock_state().pages[0].add_object_start(1, 0);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "object start offset must be inside its page")]
fn page_object_index_rejects_out_of_page_start_offsets() {
    let heap = Heap::new(HeapConfig::default());
    heap.lock_state().pages[0].add_object_start(LOGICAL_PAGE_SIZE, 0);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "object start offset must be word aligned")]
fn page_object_index_rebuild_rejects_invalid_stored_offsets() {
    let heap = Heap::new(HeapConfig::default());
    let mut state = heap.lock_state();
    state.pages[0].object_starts.push((1, 0));
    state.pages[0].rebuild_object_start_bitmap();
}

#[test]
fn page_object_start_bitmap_uses_word_rank_and_keeps_extent_continuations_unindexed() {
    let heap = Heap::new(HeapConfig::default());
    let mut state = heap.lock_state();
    let base = state.page_range.as_ref().map_or(0, PageRange::base_address);
    assert!(base >= MIN_HEAP_ADDRESS);

    let offsets = [4095 * 8, 512 * 8, 511 * 8, 64 * 8, 63 * 8, 0];
    for (index, offset) in offsets.into_iter().enumerate() {
        state.pages[0].add_object_start(offset, index + 10);
    }
    for (index, offset) in offsets.into_iter().enumerate() {
        assert_eq!(state.object_index_at(base + offset), Some(index + 10));
    }
    state.pages[0].add_object_start(511 * 8, 99);
    assert_eq!(state.object_index_at(base + 511 * 8), Some(99));
    assert_eq!(state.object_index_at(base + 512 * 8), Some(11));
    assert_eq!(state.object_index_at(base + 8), None);
    assert_eq!(state.object_index_at(base + 63 * 8 + 1), None);
    assert_eq!(state.object_index_at(base + LOGICAL_PAGE_SIZE), None);
    assert_eq!(state.object_index_at(base + LOGICAL_PAGE_SIZE + 8), None);

    state.pages[1].extent_owner = Some(10);
    assert_eq!(state.object_index_at(base + LOGICAL_PAGE_SIZE), None);
}

#[test]
fn large_object_extent_pages_do_not_add_interior_object_starts() {
    let heap = Heap::new(HeapConfig {
        dynamic_space_size: 4 * LOGICAL_PAGE_SIZE,
        ..HeapConfig::default()
    });
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let large = heap
        .alloc_large(&mut thread, TypeTag { widetag: 13 }, 4096)
        .unwrap_or(Word::NIL);
    let state = heap.lock_state();
    let Some(index) = state.object_index_at(large.address()) else {
        panic!("large object start should be indexed");
    };
    let Some(first_page) = state.page_index(large.address()) else {
        panic!("large object start should have a page");
    };
    assert_eq!(state.pages[first_page].extent_owner, Some(index));
    assert_eq!(state.pages[first_page + 1].extent_owner, Some(index));
    let continuation = state
        .page_range
        .as_ref()
        .and_then(|range| range.page_address(first_page + 1))
        .unwrap_or(0);
    assert_ne!(continuation, 0);
    assert_eq!(state.object_index_at(continuation), None);
    assert!(
        Heap::find(
            &state,
            Word::pointer(continuation, crate::LowTag::OtherPointer)
        )
        .is_none()
    );
    drop(state);
    heap.unregister_thread(&thread);
}

#[test]
fn rebuild_skips_dead_unforwarded_and_out_of_range_objects() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let live = heap
        .alloc_large(&mut thread, TypeTag { widetag: 13 }, 4096)
        .unwrap_or(Word::NIL);
    let dead = heap
        .alloc_large(&mut thread, TypeTag { widetag: 13 }, 4096)
        .unwrap_or(Word::NIL);
    let mut state = heap.lock_state();
    let (Some(live_index), Some(dead_index)) = (
        state.object_index_at(live.address()),
        state.object_index_at(dead.address()),
    ) else {
        panic!("large objects should be indexed");
    };
    state.objects[dead_index].alive = false;
    let stray = state.objects[live_index].start;
    state.objects[live_index].start = 0;
    state.rebuild_object_starts();
    assert_eq!(state.object_index_at(dead.address()), None);
    assert_eq!(state.object_index_at(live.address()), None);
    state.objects[live_index].start = stray;
    state.rebuild_object_starts();
    assert_eq!(state.object_index_at(live.address()), Some(live_index));
    drop(state);
    heap.unregister_thread(&thread);
}
