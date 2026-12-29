//! Lookups that find no object, no slot or no live copy change nothing.
//!
//! The coverage summary counts the best single instance of a generic function,
//! so each helper here takes every path of the function through one closure type.

use crate::heap::Heap;
use crate::{HeapConfig, LowTag, StorageCondition, Thread, ThreadAccess, TypeTag, Word};

const RECORD: TypeTag = TypeTag { widetag: 0x55 };
const SLOTS: usize = 3;

fn look(access: &ThreadAccess<'_>, object: Word, slot: usize) -> Option<(u8, Option<Word>)> {
    access.with_object_words(object, |widetag, payload| (widetag, payload(slot)))
}

fn store(access: &mut ThreadAccess<'_>, object: Word, slot: Option<usize>) -> Option<()> {
    access.store_chosen_object_word(object, Word::TRUE, |_, _| slot)
}

fn store_range(thread: &mut Thread, object: Word, first: usize) -> Option<()> {
    let values = [Word::fixnum(1), Word::fixnum(2)].into_iter();
    thread.store_chosen_object_words(object, values, |_, _| Some(first))
}

#[test]
fn cdr_car_rejects_a_missing_cdr_slot() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    heap.register_thread(&mut thread)?;
    let record = heap.alloc(&mut thread, RECORD, 0)?;
    assert_eq!(heap.read_cdr_car(record), None);
    heap.unregister_thread(&thread);
    Ok(())
}

fn record_index(heap: &Heap, object: Word) -> usize {
    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    Heap::find(&state, object).unwrap_or(usize::MAX)
}

#[test]
fn words_are_seen_and_stored_only_in_the_payload_of_a_header_object() -> Result<(), StorageCondition>
{
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    let mut stranger = crate::OwnedThread::new(Thread::new());
    heap.register_thread(&mut thread)?;
    let record = heap.alloc(&mut thread, RECORD, SLOTS)?;
    let cons = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;

    assert_eq!(store_range(&mut stranger, record, 0), None);
    assert_eq!(store_range(&mut thread, record, SLOTS - 1), None);
    assert_eq!(store_range(&mut thread, record, 0), Some(()));

    let mut outside = ThreadAccess::new(&mut stranger);
    assert_eq!(look(&outside, record, 0), None);
    assert_eq!(store(&mut outside, record, Some(0)), None);

    let mut access = ThreadAccess::new(&mut thread);
    assert_eq!(store(&mut access, record, Some(SLOTS - 1)), Some(()));
    for (object, slot) in [
        (record, None),
        (record, Some(SLOTS)),
        (record, Some(usize::MAX)),
        (cons, Some(0)),
        (Word::fixnum(1), Some(0)),
    ] {
        assert_eq!(store(&mut access, object, slot), None, "{slot:?}");
    }
    for (slot, word) in [
        (0, Some(Word::fixnum(1))),
        (1, Some(Word::fixnum(2))),
        (SLOTS - 1, Some(Word::TRUE)),
        (SLOTS, None),
        (usize::MAX, None),
    ] {
        assert_eq!(look(&access, record, slot), Some((RECORD.widetag, word)));
    }
    assert_eq!(look(&access, cons, 0), None);
    assert_eq!(look(&access, Word::fixnum(1), 0), None);
    assert_eq!(heap.read_word(cons, 0), Some(Word::NIL));

    let index = record_index(&heap, record);
    heap.lock_state().objects[index].words.retire();
    assert_eq!(look(&access, record, 0), None);
    assert_eq!(store(&mut access, record, Some(0)), None);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_forwarding_chain_without_a_live_end_finds_nothing() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    heap.register_thread(&mut thread)?;
    let moved = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let copy = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let (from, to) = (record_index(&heap, moved), record_index(&heap, copy));
    let as_function = Word::pointer(moved.address(), LowTag::Function);
    assert_eq!(heap.forwarded_word(as_function), None);

    let forward = |target| {
        let mut state = heap.lock_state();
        state.objects[from].alive = false;
        state.objects[from].forwarded_to = Some(target);
        let found = Heap::find(&state, moved);
        drop(state);
        (found, heap.forwarded_word(moved))
    };
    assert_eq!(forward(to), (Some(to), Some(copy)));
    assert_eq!(forward(from), (None, None), "a cycle");
    assert_eq!(forward(usize::MAX), (None, None), "no such record");
    heap.lock_state().objects[to].alive = false;
    assert_eq!(forward(to), (None, None), "a dead copy");
    heap.unregister_thread(&thread);
    Ok(())
}

#[cfg(feature = "test-support")]
#[test]
fn the_forwarded_object_count_is_that_of_the_registered_heap() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    let count = |thread: &mut crate::OwnedThread| {
        ThreadAccess::new(thread).forwarded_object_count_for_test()
    };
    assert_eq!(count(&mut thread), 0);

    heap.register_thread(&mut thread)?;
    let moved = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let copy = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let (from, to) = (record_index(&heap, moved), record_index(&heap, copy));
    assert_eq!(count(&mut thread), 0);
    heap.lock_state().objects[from].forwarded_to = Some(to);
    assert_eq!(count(&mut thread), 1);
    heap.unregister_thread(&thread);
    Ok(())
}
