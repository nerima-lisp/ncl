use crate::heap::Heap;
use crate::{HeapConfig, StorageCondition, Thread, Word};
use std::cell::Cell;

fn strict_heap() -> Heap {
    let heap = Heap::new(HeapConfig::default());
    heap.set_strict_forwarding(true);
    heap
}

fn generation(heap: &Heap, object: Word) -> Option<u8> {
    let state = heap.lock_state();
    let index = Heap::find(&state, object)?;
    state.objects.get(index).map(|object| object.generation)
}

fn is_remembered(heap: &Heap, object: Word) -> bool {
    let state = heap.lock_state();
    let index = Heap::find(&state, object);
    state
        .dirty_cards
        .iter()
        .any(|(dirty, _)| Some(*dirty) == index)
}

/// The first word of the object in the second word of `parent`.
fn child_value(heap: &Heap, parent: Word) -> Option<Word> {
    heap.read_word(heap.read_word(parent, 1)?, 0)
}

#[test]
fn a_promoted_object_is_remembered_until_its_referent_grows_old() -> Result<(), StorageCondition> {
    let heap = strict_heap();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let parent = Cell::new(heap.alloc_cons(&mut thread, Word::fixnum(1), Word::NIL)?);
    let token = thread.push_root_cell(&parent);
    assert_eq!(heap.collect(false), Ok(()));
    let child = heap.alloc_cons(&mut thread, Word::fixnum(7), Word::NIL)?;
    assert!(heap.write_word_at(parent.get(), 1, child));
    heap.barrier(parent.get(), 1);

    let mut seen = Vec::new();
    for _ in 0..3 {
        assert_eq!(heap.collect(false), Ok(()));
        assert_eq!(child_value(&heap, parent.get()), Some(Word::fixnum(7)));
        let child = heap.read_word(parent.get(), 1).unwrap_or(Word::NIL);
        let ages = [parent.get(), child].map(|object| generation(&heap, object));
        seen.push((ages, is_remembered(&heap, parent.get())));
    }
    assert_eq!(
        seen,
        [
            ([Some(2), Some(1)], true),
            ([Some(2), Some(2)], false),
            ([Some(2), Some(2)], false),
        ]
    );
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn an_object_stays_remembered_while_one_of_its_referents_is_young() -> Result<(), StorageCondition>
{
    let heap = strict_heap();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let parent = Cell::new(heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?);
    let token = thread.push_root_cell(&parent);
    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
    }
    for round in 0..8 {
        let slot = round % 2;
        let value = i64::try_from(round).unwrap_or(-1);
        let child = heap.alloc_cons(&mut thread, Word::fixnum(value), Word::NIL)?;
        assert!(heap.write_word_at(parent.get(), slot, child));
        heap.barrier(parent.get(), slot);
        assert_eq!(heap.collect(round == 5), Ok(()));
        assert!(is_remembered(&heap, parent.get()));
        let kept = [slot, 1 - slot].map(|slot| {
            let child = heap.read_word(parent.get(), slot)?;
            heap.read_word(child, 0)
        });
        let previous = (round > 0).then(|| Word::fixnum(value - 1));
        assert_eq!(kept, [Some(Word::fixnum(value)), previous]);
    }
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn only_a_full_collection_reads_old_objects_that_are_not_remembered() -> Result<(), StorageCondition>
{
    let heap = strict_heap();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let child = heap.alloc_cons(&mut thread, Word::fixnum(7), Word::NIL)?;
    let parent = Cell::new(heap.alloc_cons(&mut thread, Word::NIL, child)?);
    let token = thread.push_root_cell(&parent);
    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
    }
    let child = heap.read_word(parent.get(), 1).unwrap_or(Word::NIL);
    thread.read_only_from(&[0; 4]);
    let reached = [false, true].map(|full| {
        let mut state = heap.lock_state();
        let roots = Heap::snapshot_roots(&state);
        let live = Heap::mark_roots(&mut state, &roots, full);
        [parent.get(), child]
            .map(|object| Heap::find(&state, object).is_some_and(|index| live.contains(index)))
    });
    assert_eq!(reached, [[true, false], [true, true]]);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[cfg(feature = "test-support")]
#[test]
#[should_panic(expected = "without a dirty card")]
fn strict_forwarding_reports_a_store_without_its_barrier() {
    let heap = strict_heap();
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let Ok(parent) = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL) else {
        return;
    };
    let parent = Cell::new(parent);
    let _token = heap.push_root_cell(&parent);
    let promoted = [(); 2].map(|()| heap.collect(false));
    assert_eq!(promoted, [Ok(()), Ok(())]);
    let Ok(child) = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL) else {
        return;
    };
    assert!(heap.write_word_at(parent.get(), 1, child));
    let _ = heap.collect(false);
}
