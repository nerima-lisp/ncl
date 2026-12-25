use super::super::Heap;
use super::reclaim::{EvacuationPages, allocate_copy, reclaim_empty_pages};
use super::{LiveSet, PageError};
use crate::heap::LOGICAL_PAGE_SIZE;
use crate::heap_state::{HeapWords, Object};
use crate::{HeapConfig, PageKind, SafepointState, StorageCondition, Thread, TypeTag, Word};

fn checked_index(index: Option<usize>, len: usize, message: &str) -> usize {
    let index = index.unwrap_or(usize::MAX);
    assert!(index < len, "{message}");
    index
}

fn make_candidate_page_reclaimable(heap: &Heap, object: Word) {
    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let object_index = checked_index(
        Heap::find(&state, object),
        state.objects.len(),
        "allocation record is reconciled",
    );
    let page = checked_index(
        state.page_index(object.address()),
        state.pages.len(),
        "allocation page remains indexed",
    );
    let Some(object) = state.objects.get_mut(object_index) else {
        return;
    };
    let bytes = object.words.len() * 8;
    object.alive = false;
    state.used = state.used.saturating_sub(bytes);
    let Some(metadata) = state.pages.get_mut(page) else {
        return;
    };
    metadata.clear_object_starts();
    drop(state);
}

#[test]
fn collection_reports_an_existing_page_error_before_scanning_roots() {
    let heap = Heap::new(HeapConfig::default());
    heap.lock_state().pending_page_error = Some(PageError::AdviceFailed);

    assert_eq!(heap.collect(true), Err(PageError::AdviceFailed));
}

fn dead_object_on_page(pointer: core::ptr::NonNull<u64>) -> Object {
    // SAFETY: the test commits and clears this page before constructing its one-word record.
    let words = unsafe { HeapWords::new(pointer, 1) };
    Object {
        words,
        start: pointer.as_ptr().addr(),
        kind: PageKind::HeaderObject,
        widetag: 8,
        generation: 0,
        survived: 0,
        pinned: false,
        weak: None,
        finalizer: None,
        alive: false,
        forwarded_to: None,
    }
}

#[test]
fn dead_objects_are_retired_only_after_their_group_is_reclaimed() -> Result<(), String> {
    let heap = Heap::new(HeapConfig {
        dynamic_space_size: 4 * LOGICAL_PAGE_SIZE,
        bytes_considered_between_gcs: LOGICAL_PAGE_SIZE,
    });
    let mut state = heap.lock_state();
    let range = state
        .page_range
        .as_ref()
        .ok_or_else(|| "test heap reserves a page range".to_owned())?;
    let pages_per_group = range.pages_per_group();
    assert!(range.group_count() >= 2, "fixture has two commit groups");
    let non_reclaimable_page = pages_per_group;

    let range = state
        .page_range
        .as_mut()
        .ok_or_else(|| "test heap reserves a page range".to_owned())?;
    for page in [0, non_reclaimable_page] {
        assert_eq!(range.commit_page(page), Ok(()));
        assert_eq!(range.clear_page(page), Ok(()));
    }
    let first_pointer = range
        .page_words_pointer(0)
        .ok_or_else(|| "first test page has an address".to_owned())?;
    let non_reclaimable_pointer = range
        .page_words_pointer(non_reclaimable_page)
        .ok_or_else(|| "second-group test page has an address".to_owned())?;
    assert_eq!(range.group_for_page(0), Some(0));
    assert_eq!(range.group_for_page(non_reclaimable_page), Some(1));

    state.objects.push(dead_object_on_page(first_pointer));
    state
        .objects
        .push(dead_object_on_page(non_reclaimable_pointer));
    state.used = 2 * core::mem::size_of::<u64>();
    let first_metadata = state
        .pages
        .get_mut(0)
        .ok_or_else(|| "first test page has metadata".to_owned())?;
    first_metadata.kind = Some(PageKind::HeaderObject);
    first_metadata.used_bytes = core::mem::size_of::<u64>();
    first_metadata.owner = Some(0);
    let non_reclaimable_metadata = state
        .pages
        .get_mut(non_reclaimable_page)
        .ok_or_else(|| "second-group test page has metadata".to_owned())?;
    non_reclaimable_metadata.kind = Some(PageKind::HeaderObject);
    non_reclaimable_metadata.pinned = true;
    non_reclaimable_metadata.used_bytes = core::mem::size_of::<u64>();
    non_reclaimable_metadata.owner = Some(1);

    let mut committed_groups = Vec::new();
    let result = reclaim_empty_pages(&mut state, |range, group| {
        if range.is_group_committed(group) == Some(true) {
            committed_groups.push(group);
        }
        range.decommit_group(group)
    });

    assert_eq!(result, Ok(()));
    assert_eq!(committed_groups, vec![0]);
    assert!(
        state
            .objects
            .first()
            .is_some_and(|object| object.forwarded_to.is_none() && object.words.is_empty()),
        "the dead non-forwarded record in the reclaimed group is retired"
    );
    assert!(
        state
            .objects
            .get(1)
            .is_some_and(|object| !object.words.is_empty()),
        "the dead record in the non-reclaimable group is preserved"
    );
    assert!(
        state
            .pages
            .first()
            .is_some_and(|metadata| metadata.kind.is_none()),
        "reclaimed page metadata is reset"
    );
    assert!(
        state
            .pages
            .get(non_reclaimable_page)
            .is_some_and(|metadata| metadata.pinned),
        "non-reclaimable page metadata is preserved"
    );
    let range = state
        .page_range
        .as_ref()
        .ok_or_else(|| "test heap retains its page range".to_owned())?;
    assert_eq!(range.is_group_committed(0), Some(false));
    assert_eq!(range.is_group_committed(1), Some(true));
    drop(state);
    Ok(())
}

#[test]
fn failed_decommit_keeps_candidate_page_committed_and_unavailable() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let allocation = heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0);
    assert!(
        allocation.is_ok(),
        "failure fixture must allocate an object"
    );
    let object = allocation.unwrap_or(Word::NIL);
    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let object_index = checked_index(
        Heap::find(&state, object),
        state.objects.len(),
        "allocation record is reconciled",
    );
    let page = checked_index(
        state.page_index(object.address()),
        state.pages.len(),
        "allocation page remains indexed",
    );
    let range = state.page_range.as_ref();
    assert!(range.is_some(), "reserved range remains available");
    let Some(range) = range else { return };
    let target_group = checked_index(
        range.group_for_page(page),
        range.group_count(),
        "allocation page belongs to a VM group",
    );
    let Some(object) = state.objects.get_mut(object_index) else {
        return;
    };
    object.alive = false;

    let mut injected = false;
    let result = reclaim_empty_pages(&mut state, |range, group| {
        if group == target_group && range.is_group_committed(group) == Some(true) {
            injected = true;
            Err(PageError::AdviceFailed)
        } else {
            Ok(())
        }
    });

    assert_eq!(result, Err(PageError::AdviceFailed));
    assert!(
        injected,
        "the candidate page group's decommit was attempted"
    );
    assert!(
        state
            .pages
            .get(page)
            .is_some_and(|metadata| metadata.kind == Some(PageKind::HeaderObject)),
        "failed page metadata remains available"
    );
    assert!(
        state
            .pages
            .get(page)
            .is_some_and(|metadata| !metadata.object_starts.is_empty()),
        "failed page remains unavailable to page selectors"
    );
    assert!(
        state
            .objects
            .get(object_index)
            .is_some_and(|object| !object.words.is_empty())
    );
    let range = state.page_range.as_ref();
    assert!(range.is_some(), "reserved range remains");
    let Some(range) = range else { return };
    assert_eq!(range.is_group_committed(target_group), Some(true));
    drop(state);
    heap.unregister_thread(&thread);
}

#[test]
fn collection_decommit_failure_restores_stw_and_surfaces_on_allocation() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    let allocation = heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0);
    assert!(
        allocation.is_ok(),
        "failure fixture must allocate an object"
    );
    let object = allocation.unwrap_or(Word::NIL);
    let address = object.address();
    make_candidate_page_reclaimable(&heap, object);

    let mut attempted_committed_group = false;
    let result = heap.collect_with_thread_and_decommit(&mut thread, true, |range, group| {
        if range.is_group_committed(group) == Some(true) {
            attempted_committed_group = true;
            Err(PageError::AdviceFailed)
        } else {
            Ok(())
        }
    });

    assert_eq!(result, Err(PageError::AdviceFailed));
    assert!(
        attempted_committed_group,
        "empty committed group was decommitted"
    );
    assert_eq!(thread.state, SafepointState::Running);
    assert_eq!(thread.bytes_cons, 0);
    assert!(
        !heap
            .stop_world
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .requested
    );
    {
        let state = heap.lock_state();
        let page = checked_index(
            state.page_index(address),
            state.pages.len(),
            "failed page remains indexed",
        );
        assert_eq!(
            state.pages.get(page).map(|metadata| metadata.kind),
            Some(Some(PageKind::HeaderObject))
        );
        let range = state.page_range.as_ref();
        assert!(range.is_some(), "reserved range remains");
        let Some(range) = range else { return };
        let group = checked_index(
            range.group_for_page(page),
            range.group_count(),
            "page has a VM group",
        );
        assert_eq!(range.is_group_committed(group), Some(true));
        assert_eq!(state.pending_page_error, Some(PageError::AdviceFailed));
    }

    assert_eq!(
        heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0),
        Err(StorageCondition::PageOperationFailed)
    );
    let replacement = heap.alloc(&mut thread, TypeTag { widetag: 8 }, 0);
    assert!(
        replacement.is_ok(),
        "allocation resumes after reporting the error"
    );
    let replacement = replacement.unwrap_or(Word::NIL);
    {
        let state = heap.lock_state();
        let page = checked_index(
            state.page_index(address),
            state.pages.len(),
            "failed page remains indexed",
        );
        let replacement_page = checked_index(
            state.page_index(replacement.address()),
            state.pages.len(),
            "replacement has an allocated page",
        );
        assert_ne!(replacement_page, page, "failed candidate stays unavailable");
        assert_eq!(state.pending_page_error, None);
    }
    heap.unregister_thread(&thread);
}

#[test]
fn survivors_fill_one_page_after_another_for_each_kind_and_generation()
-> Result<(), StorageCondition> {
    const ITEMS: usize = 1200;
    const CONSES: usize = 2 * ITEMS;
    const RECORD_WORDS: usize = 8;

    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let list = std::cell::Cell::new(Word::NIL);
    let token = thread.push_root_cell(&list);
    for index in 0..ITEMS {
        let value = Word::fixnum(i64::try_from(index).unwrap_or(-1));
        let record = heap.alloc(&mut thread, TypeTag { widetag: 0x55 }, RECORD_WORDS - 1)?;
        assert!(heap.write_word_at(record, RECORD_WORDS - 1, value));
        let item = heap.alloc_cons(&mut thread, value, record)?;
        list.set(heap.alloc_cons(&mut thread, item, list.get())?);
    }

    for generation in [1, 2] {
        assert_eq!(heap.collect(false), Ok(()));
        let state = heap.lock_state();
        for (kind, bytes) in [
            (PageKind::Cons, CONSES * 16),
            (PageKind::HeaderObject, ITEMS * RECORD_WORDS * 8),
        ] {
            let filled = state
                .pages
                .iter()
                .filter(|page| page.kind == Some(kind) && page.generation == generation)
                .count();
            assert_eq!(filled, bytes.div_ceil(LOGICAL_PAGE_SIZE), "{kind:?}");
        }
        for object in state.objects.iter().filter(|object| object.alive) {
            let page = state
                .page_index(object.start)
                .and_then(|page| state.pages.get(page));
            assert_eq!(object.generation, generation);
            assert!(page.is_some_and(|page| {
                page.kind == Some(object.kind) && page.generation == object.generation
            }));
        }
        drop(state);
    }

    let mut cell = list.get();
    for index in (0..ITEMS).rev() {
        let value = Some(Word::fixnum(i64::try_from(index).unwrap_or(-1)));
        let item = heap.read_word(cell, 0).unwrap_or(Word::NIL);
        let record = heap.read_word(item, 1).unwrap_or(Word::NIL);
        assert_eq!(heap.read_word(item, 0), value);
        assert_eq!(heap.read_word(record, RECORD_WORDS - 1), value);
        cell = heap.read_word(cell, 1).unwrap_or(Word::NIL);
    }
    assert_eq!(cell, Word::NIL);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn copying_resumes_on_the_emptiest_page_of_its_kind_and_generation() {
    let heap = Heap::new(HeapConfig::default());
    let mut state = heap.lock_state();
    for (page, used_bytes) in [(0, 160), (1, 16), (2, 320)] {
        let range = state.page_range.as_mut();
        assert_eq!(range.map(|range| range.commit_page(page)), Some(Ok(())));
        let metadata = &mut state.pages[page];
        metadata.kind = Some(PageKind::Cons);
        metadata.generation = 2;
        metadata.evacuation = true;
        metadata.used_bytes = used_bytes;
    }
    let mut evacuation = EvacuationPages::resume(&state.pages);
    let source = [1, 2];
    let mut copy = |kind, generation| {
        allocate_copy(
            &mut state,
            &mut evacuation,
            kind,
            generation,
            source.as_ptr(),
            2,
        )
        .map(|(_, _, page, offset)| (page, offset))
    };
    assert_eq!(copy(PageKind::Cons, 2), Some((1, 16)));
    assert_eq!(copy(PageKind::Cons, 1), Some((3, 0)));
    assert_eq!(copy(PageKind::HeaderObject, 2), Some((4, 0)));
    assert_eq!(copy(PageKind::Cons, 2), Some((1, 32)));
    drop(state);
}

#[test]
fn survivors_stay_in_place_when_no_page_is_free() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig {
        dynamic_space_size: 2 * LOGICAL_PAGE_SIZE,
        ..HeapConfig::default()
    });
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let list = std::cell::Cell::new(Word::NIL);
    let token = thread.push_root_cell(&list);
    let record = heap.alloc(&mut thread, TypeTag { widetag: 0x55 }, 1)?;
    assert!(heap.write_word_at(record, 1, Word::fixnum(41)));
    list.set(heap.alloc_cons(&mut thread, record, Word::NIL)?);
    list.set(heap.alloc_cons(&mut thread, Word::fixnum(42), list.get())?);
    let before = list.get();

    assert_eq!(heap.collect(false), Ok(()));

    assert_eq!(list.get(), before);
    assert_eq!(heap.read_word(before, 0), Some(Word::fixnum(42)));
    let tail = heap.read_word(before, 1).unwrap_or(Word::NIL);
    assert_eq!(heap.read_word(tail, 0), Some(record));
    assert_eq!(heap.read_word(record, 1), Some(Word::fixnum(41)));
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn only_words_to_objects_this_collection_moved_are_relocated() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    // The dropped object leaves a free page below the first cons, so the second
    // move does not take the page that holds the first forwarder.
    let words = LOGICAL_PAGE_SIZE / core::mem::size_of::<u64>() - 1;
    heap.alloc_large(&mut thread, TypeTag { widetag: 0x55 }, words)?;
    let root = std::cell::Cell::new(heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?);
    let token = thread.push_root_cell(&root);
    let old_word = root.get();
    thread.callee_saved = [0; 16];
    thread.stack_bounds = None;
    thread.conservative_roots.clear();
    assert_eq!(heap.collect(true), Ok(()));
    let current = root.get();
    assert_ne!(current, old_word);

    let mut state = heap.lock_state();
    let current_index = Heap::find_raw(&state, current);
    let mut live = LiveSet::new(state.objects.len());
    assert!(current_index.is_some_and(|index| live.insert(index)));
    Heap::move_live_objects(&mut state, &mut live);

    let forwarder = Heap::find_raw(&state, old_word).and_then(|index| state.objects.get(index));
    assert_eq!(
        forwarder.map(|object| object.forwarded_to),
        Some(current_index)
    );
    assert_eq!(Heap::relocated_address(&state, &live, old_word), None);
    let copy = state.objects.last().map(|object| object.start);
    assert_ne!(copy, Some(current.address()));
    assert_eq!(Heap::relocated_address(&state, &live, current), copy);
    drop(state);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}
