use super::*;

#[test]
fn full_live_page_heap_rejects_then_reuses_large_extent() -> Result<(), StorageCondition> {
    use crate::heap::pages::LOGICAL_PAGE_SIZE;

    let heap = Heap::new(HeapConfig {
        dynamic_space_size: 2 * LOGICAL_PAGE_SIZE,
        ..HeapConfig::default()
    });
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    let tag = TypeTag { widetag: 8 };
    let words = LOGICAL_PAGE_SIZE / std::mem::size_of::<u64>() - 1;
    let mut first = heap.alloc_large(&mut thread, tag, words)?;
    assert_ne!(first, Word::NIL);
    let first_root = thread.push_root(&mut first);
    let mut second = heap.alloc_large(&mut thread, tag, words)?;
    assert_ne!(second, Word::NIL);
    let second_root = thread.push_root(&mut second);
    let before = heap.gc_epoch();
    assert_eq!(
        heap.alloc_large(&mut thread, tag, words),
        Err(StorageCondition::CapacityExceeded)
    );
    assert!(heap.gc_epoch() >= before + 2);
    assert!(thread.pop_root(second_root));
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    assert_eq!(heap.collect(true), Ok(()));
    assert!(heap.alloc_large(&mut thread, tag, words).is_ok());
    assert!(thread.pop_root(first_root));
    Ok(())
}

#[test]
fn oversized_header_allocations_are_rejected_before_allocation() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let tag = TypeTag { widetag: 8 };
    assert_eq!(
        heap.alloc(&mut thread, tag, usize::MAX),
        Err(StorageCondition::InvalidSize)
    );
    assert_eq!(
        heap.alloc_large(&mut thread, tag, usize::MAX),
        Err(StorageCondition::InvalidSize)
    );
}

#[test]
fn heap_capacity_is_the_only_limit_on_an_object_size() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    let tag = TypeTag { widetag: 8 };
    let capacity = heap.dynamic_space_size() / std::mem::size_of::<u64>();
    let words = capacity / 2;
    let mut object = heap.alloc(&mut thread, tag, words)?;
    let root = thread.push_root(&mut object);
    assert!(heap.write_word_at(object, words - 1, Word::fixnum(42)));
    for (requested, expected) in [
        (words, StorageCondition::CapacityExceeded),
        (capacity, StorageCondition::CapacityExceeded),
        (usize::MAX / 8 - 1, StorageCondition::CapacityExceeded),
        (usize::MAX / 8, StorageCondition::InvalidSize),
    ] {
        assert_eq!(heap.alloc(&mut thread, tag, requested), Err(expected));
    }
    assert_eq!(heap.read_word(object, words - 1), Some(Word::fixnum(42)));
    assert!(thread.pop_root(root));
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    assert_eq!(heap.collect(true), Ok(()));
    assert!(heap.alloc(&mut thread, tag, words).is_ok());
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn page_operations_reject_invalid_indices_and_uncommitted_pages()
-> Result<(), crate::heap::pages::PageError> {
    use crate::heap::pages::{PageError, PageRange};

    assert!(matches!(
        PageRange::reserve(usize::MAX),
        Err(PageError::AddressSpaceOverflow)
    ));
    let mut range = PageRange::reserve(HeapConfig::default().dynamic_space_size)?;
    assert_eq!(range.clear_page(0), Err(PageError::PageNotCommitted));
    for page in [range.page_count(), usize::MAX] {
        assert_eq!(range.page_address(page), None);
        assert_eq!(range.page_pointer(page), None);
        assert_eq!(range.page_words_pointer(page), None);
        assert_eq!(range.commit_page(page), Err(PageError::PageOutOfBounds));
        assert_eq!(range.clear_page(page), Err(PageError::PageOutOfBounds));
    }
    for group in [range.group_count(), usize::MAX] {
        assert_eq!(range.pages_in_group(group), None);
        assert_eq!(
            range.decommit_group(group),
            Err(PageError::GroupOutOfBounds)
        );
    }
    assert_eq!(range.decommit_group(0), Ok(()));
    assert_eq!(range.commit_page(0), Ok(()));
    assert_eq!(range.commit_page(0), Ok(()));
    assert_eq!(range.is_group_committed(0), Some(true));
    Ok(())
}

#[test]
fn full_tlab_allocation_log_is_reconciled_and_reset_at_collection() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let capacity = thread.pending_allocations.len();
    assert_eq!(capacity, 4096);

    for _ in 0..capacity {
        let allocation = heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0);
        assert!(
            allocation.is_ok(),
            "allocation log fixture must fill the TLAB"
        );
    }
    assert_eq!(thread.pending_allocation_count(), capacity);
    {
        let state = heap.lock_state();
        assert!(state.objects.is_empty());
        assert_eq!(
            state
                .pages
                .iter()
                .map(|page| page.object_starts.len())
                .sum::<usize>(),
            0
        );
    }

    let epoch = heap.gc_epoch();
    assert_eq!(heap.collect(false), Ok(()));
    assert_eq!(heap.gc_epoch(), epoch + 1);
    assert_eq!(thread.pending_allocation_count(), 0);

    let next = heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0);
    assert!(
        next.is_ok(),
        "allocation should resume after log retirement"
    );
    let next = next.unwrap_or(Word::NIL);
    assert_eq!(heap.gc_epoch(), epoch + 1);
    assert_eq!(thread.pending_allocation_count(), 1);
    assert_eq!(heap.widetag(next), Some(8));
    assert_eq!(thread.reconciled_allocation_count(), 1);

    let state = heap.lock_state();
    assert!(
        state.objects.len() < capacity,
        "dead records must be compacted after a minor collection"
    );
    let index = Heap::find(&state, next).unwrap_or(usize::MAX);
    assert!(
        index < state.objects.len(),
        "post-collection object start must be rebuilt"
    );
    let Some(object) = state.objects.get(index) else {
        return;
    };
    assert_eq!(object.words.len(), 1);
    assert_eq!(object.kind, PageKind::HeaderObject);
    assert_eq!(state.object_index_at(next.address()), Some(index));
    drop(state);
    heap.unregister_thread(&thread);
}

#[test]
fn lookup_miss_and_thread_exit_reconcile_only_required_allocation_records() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let first = heap
        .alloc(&mut thread, TypeTag { widetag: 8 }, 2)
        .unwrap_or(Word::NIL);
    let second = heap
        .alloc(&mut thread, TypeTag { widetag: 8 }, 0)
        .unwrap_or(Word::NIL);
    let last = heap
        .alloc(&mut thread, TypeTag { widetag: 8 }, 0)
        .unwrap_or(Word::NIL);
    assert_eq!(thread.pending_allocation_count(), 3);
    assert_eq!(thread.reconciled_allocation_count(), 0);

    let interior = Word::pointer(first.address() + 8, crate::LowTag::OtherPointer);
    assert_eq!(heap.widetag(interior), None);
    assert_eq!(thread.reconciled_allocation_count(), 0);
    assert_eq!(heap.widetag(first), Some(8));
    assert_eq!(thread.reconciled_allocation_count(), 1);
    assert_eq!(heap.widetag(second), Some(8));
    assert_eq!(thread.reconciled_allocation_count(), 2);
    assert_eq!(heap.lock_state().objects.len(), 2);

    heap.unregister_thread(&thread);
    assert_eq!(thread.reconciled_allocation_count(), 3);
    let state = heap.lock_state();
    assert_eq!(state.objects.len(), 3);
    assert!(Heap::find(&state, last).is_some());
}

#[test]
fn conservative_root_pins_page_across_collections_and_refill() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let value = heap
        .alloc_cons(&mut thread, Word::fixnum(17), Word::NIL)
        .unwrap_or(Word::NIL);
    let address = value.address();
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    crate::publish_conservative_root(&mut thread, value);

    assert_eq!(heap.collect(false), Ok(()));
    assert_eq!(value.address(), address);
    let (page_pinned, committed) = {
        let state = heap.lock_state();
        let page = state.page_index(address).unwrap_or(usize::MAX);
        assert!(
            page < state.pages.len(),
            "conservative root page remains indexed"
        );
        let page_pinned = state
            .pages
            .get(page)
            .is_some_and(|metadata| metadata.pinned);
        let range = state.page_range.as_ref();
        assert!(range.is_some(), "heap retains its reserved page range");
        let Some(range) = range else { return };
        let group = range.group_for_page(page).unwrap_or(usize::MAX);
        let committed = range.is_group_committed(group);
        drop(state);
        (page_pinned, committed)
    };
    assert!(page_pinned, "conservative root pins its page");
    assert_eq!(committed, Some(true));

    crate::publish_conservative_root(&mut thread, value);
    let other = heap
        .alloc_cons(&mut thread, Word::fixnum(18), Word::NIL)
        .unwrap_or(Word::NIL);
    let other_page = {
        let state = heap.lock_state();
        state.page_index(other.address()).unwrap_or(usize::MAX)
    };
    let pinned_page = {
        let state = heap.lock_state();
        state.page_index(address).unwrap_or(usize::MAX)
    };
    assert!(other_page < heap.lock_state().pages.len());
    assert_ne!(
        other_page, pinned_page,
        "refill skips the conservatively pinned page"
    );

    assert_eq!(heap.collect(false), Ok(()));

    let (index, object_count, object_start, page_pinned, committed) = {
        let state = heap.lock_state();
        let index = Heap::find(&state, value).unwrap_or(usize::MAX);
        let object_start = state.objects.get(index).map(|object| object.start);
        let page_pinned = state.pages.get(pinned_page).is_some_and(|page| page.pinned);
        let committed = state.page_range.as_ref().and_then(|range| {
            let group = range.group_for_page(pinned_page)?;
            range.is_group_committed(group)
        });
        (
            index,
            state.objects.len(),
            object_start,
            page_pinned,
            committed,
        )
    };
    assert!(
        index < object_count,
        "conservative value remains resolvable"
    );
    assert_eq!(object_start, Some(address));
    assert!(page_pinned, "conservative page remains pinned");
    assert_eq!(committed, Some(true));
}

#[test]
fn conservative_root_pins_object_address() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let value = h
        .alloc_cons(&mut t, Word::fixnum(7), Word::NIL)
        .unwrap_or(Word::NIL);
    let mut same_page = h
        .alloc_cons(&mut t, Word::fixnum(8), Word::NIL)
        .unwrap_or(Word::NIL);
    let same_page_address = same_page.address();
    let token = t.push_root(&mut same_page);
    let address = value.address();
    crate::publish_conservative_root(&mut t, value);
    assert_eq!(h.collect(false), Ok(()));
    assert_eq!(value.address(), address);
    assert_eq!(same_page.address(), same_page_address);
    {
        let state = h.lock_state();
        assert!(Heap::find(&state, value).is_some());
        let same_page_index = Heap::find(&state, same_page).unwrap_or(usize::MAX);
        assert!(
            same_page_index < state.objects.len(),
            "same-page root remains live"
        );
        assert!(
            state
                .objects
                .get(same_page_index)
                .is_some_and(|object| object.pinned)
        );
        drop(state);
    }
    assert!(t.pop_root(token));
}

/// Fill ten one-page objects with ones, drop them, and collect.
fn drop_ten_filled_pages(heap: &Heap, thread: &mut Thread) -> Result<(), StorageCondition> {
    use crate::heap::pages::LOGICAL_PAGE_SIZE;

    let words = LOGICAL_PAGE_SIZE / std::mem::size_of::<u64>() - 1;
    let kept = std::cell::Cell::new(Word::NIL);
    let token = thread.push_root_cell(&kept);
    for _ in 0..10 {
        let object = heap.alloc_large(thread, TypeTag { widetag: 0x55 }, words)?;
        for slot in 1..=words {
            assert!(heap.write_word_at(object, slot, Word::from_bits(u64::MAX)));
        }
        kept.set(heap.alloc_cons(thread, object, kept.get())?);
    }
    assert!(thread.pop_root(token));
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    assert_eq!(heap.collect(true), Ok(()));
    Ok(())
}

fn committed_groups(heap: &Heap) -> Vec<usize> {
    let state = heap.lock_state();
    let groups = state.page_range.as_ref().map_or_else(Vec::new, |range| {
        (0..range.group_count())
            .filter(|group| range.is_group_committed(*group) == Some(true))
            .collect()
    });
    drop(state);
    groups
}

fn heap_with_interval(groups: usize) -> Heap {
    use crate::heap::pages::LOGICAL_PAGE_SIZE;

    let default = Heap::new(HeapConfig::default());
    let group_bytes = default
        .lock_state()
        .page_range
        .as_ref()
        .map_or(LOGICAL_PAGE_SIZE, PageRange::group_bytes);
    Heap::new(HeapConfig {
        bytes_considered_between_gcs: groups * group_bytes,
        ..HeapConfig::default()
    })
}

#[test]
fn a_collection_keeps_the_lowest_empty_groups_for_the_next_interval() -> Result<(), StorageCondition>
{
    let heap = heap_with_interval(3);
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    drop_ten_filled_pages(&heap, &mut thread)?;

    assert_eq!(committed_groups(&heap), vec![0, 1, 2]);
    let state = heap.lock_state();
    assert!(
        state
            .objects
            .iter()
            .all(|object| !object.alive && object.words.is_empty()),
        "records of a kept group must not view pages that allocation takes again"
    );
    drop(state);
    assert!(heap.alloc_cons(&mut thread, Word::NIL, Word::NIL).is_ok());
    assert_eq!(committed_groups(&heap), vec![0, 1, 2]);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_collection_keeps_at_most_sixteen_mebibytes_of_empty_groups() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig {
        bytes_considered_between_gcs: 32 * 1024 * 1024,
        ..HeapConfig::default()
    });
    let mut release = heap.release_surplus_groups();
    let mut state = heap.lock_state();
    let range = state
        .page_range
        .as_mut()
        .ok_or(StorageCondition::PageOperationFailed)?;
    let kept = 16 * 1024 * 1024 / range.group_bytes();
    for group in 0..=kept {
        let page = range.pages_in_group(group).map(|pages| pages.start);
        assert_eq!(page.map(|page| range.commit_page(page)), Some(Ok(())));
        assert_eq!(release(range, group), Ok(()));
    }
    drop(state);
    assert_eq!(committed_groups(&heap), (0..kept).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn strict_forwarding_gives_every_empty_group_back() -> Result<(), StorageCondition> {
    let heap = heap_with_interval(3);
    heap.set_strict_forwarding(true);
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    drop_ten_filled_pages(&heap, &mut thread)?;

    assert_eq!(committed_groups(&heap), Vec::<usize>::new());
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn releasing_all_groups_also_returns_the_ones_an_earlier_collection_kept()
-> Result<(), StorageCondition> {
    let heap = heap_with_interval(3);
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    drop_ten_filled_pages(&heap, &mut thread)?;
    assert_eq!(committed_groups(&heap), vec![0, 1, 2]);

    heap.set_release_all_groups(true);
    assert_eq!(heap.collect(true), Ok(()));

    assert_eq!(committed_groups(&heap), Vec::<usize>::new());
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn objects_on_reused_pages_start_zeroed() -> Result<(), StorageCondition> {
    use crate::heap::pages::LOGICAL_PAGE_SIZE;

    let heap = heap_with_interval(10);
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    drop_ten_filled_pages(&heap, &mut thread)?;
    let kept = committed_groups(&heap);

    let small = heap.alloc(&mut thread, TypeTag { widetag: 0x55 }, 100)?;
    let next = heap.alloc(&mut thread, TypeTag { widetag: 0x55 }, 100)?;
    let large_words = 2 * LOGICAL_PAGE_SIZE / std::mem::size_of::<u64>() - 1;
    let large = heap.alloc_large(&mut thread, TypeTag { widetag: 0x55 }, large_words)?;
    assert_eq!(committed_groups(&heap), kept, "no page needed new backing");
    for (object, words) in [(small, 100), (next, 100), (large, large_words)] {
        for slot in 1..=words {
            assert_eq!(heap.read_word(object, slot), Some(Word::from_bits(0)));
        }
    }
    heap.unregister_thread(&thread);
    Ok(())
}
