//! Reads and stores that follow one object to another under one heap lock.
//!
//! An old object is remembered only for a store that puts a heap reference in it.

use crate::heap::{Heap, State};
use crate::{
    HeapConfig, LowTag, ReferenceLayout, StorageCondition, Thread, ThreadAccess, TypeTag, Word,
};
use std::collections::HashSet;

const VECTOR: TypeTag = TypeTag { widetag: 0x55 };
/// A header object whose payload holds no references, as a number has.
const NUMBER: TypeTag = TypeTag { widetag: 0x56 };
/// Enough words for a large object, which starts in the old generation.
const SLOTS: usize = 2_000;
/// The slot of a holder that leads to its storage.
const STORAGE: usize = 1;

fn register(heap: &Heap, thread: &mut Thread) -> Result<(), StorageCondition> {
    for (tag, boxed_from) in [(VECTOR, Some(1)), (NUMBER, None)] {
        let layout = ReferenceLayout {
            reference_words: Vec::new(),
            boxed_from,
        };
        assert!(heap.register_layout(tag.widetag, layout).is_ok());
    }
    heap.register_thread(thread)
}

/// An old vector whose `STORAGE` slot leads to another old vector.
fn holder_and_storage(heap: &Heap, thread: &mut Thread) -> Result<(Word, Word), StorageCondition> {
    let holder = heap.alloc_large(thread, VECTOR, SLOTS)?;
    let storage = heap.alloc_large(thread, VECTOR, SLOTS)?;
    assert!(heap.write_word(holder, STORAGE, storage));
    Ok((holder, storage))
}

fn take_cards(heap: &Heap) -> HashSet<(usize, usize)> {
    std::mem::take(&mut heap.lock_state().dirty_cards)
}

fn collect_minor(heap: &Heap, thread: &mut Thread) {
    thread.read_only_from(&[0; 4]);
    assert_eq!(heap.collect(false), Ok(()));
}

fn word_at(payload: &[u64], slot: usize) -> Option<Word> {
    payload.get(slot).copied().map(Word::from_bits)
}

/// `Heap::read_word` counts the header, which `Heap::write_word` does not.
fn payload_word(heap: &Heap, object: Word, slot: usize) -> Option<Word> {
    heap.with_words(object, |_, word| word(slot))?
}

/// Read `slot` of the object that the `link` slot of `object` holds, or of
/// `object` itself without a `link`.
fn read(
    thread: &mut crate::OwnedThread,
    object: Word,
    link: Option<usize>,
    slot: usize,
) -> Option<Word> {
    ThreadAccess::new(thread).read_followed(
        object,
        |widetag, payload| {
            let target = link.map_or(Some(object), |link| word_at(payload, link))?;
            Some((target, widetag))
        },
        |first, second, payload| word_at(payload, slot).filter(|_| first == second),
    )
}

/// Store as `read` reads. `slot` is what the store's `choose` answers.
fn store(
    thread: &mut crate::OwnedThread,
    object: Word,
    link: Option<usize>,
    slot: Option<usize>,
    value: Word,
) -> Option<()> {
    ThreadAccess::new(thread).store_followed(
        object,
        value,
        |widetag, payload| {
            let target = link.map_or(Some(object), |link| word_at(payload, link))?;
            Some((target, widetag))
        },
        |first, second, _| slot.filter(|_| first == second),
    )
}

#[test]
fn a_store_is_recorded_exactly_when_its_value_refers_to_a_heap_object()
-> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let (holder, storage) = holder_and_storage(&heap, &mut thread)?;
    let cons = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let number = heap.alloc(&mut thread, NUMBER, 2)?;
    for (value, refers) in [
        (Word::fixnum(0), false),
        (Word::fixnum(-1), false),
        (Word::fixnum((1 << 62) - 1), false),
        (Word::fixnum(-(1 << 62)), false),
        (Word::character(0), false),
        (Word::character(0x10_FFFF), false),
        (Word::NIL, false),
        (Word::UNBOUND, false),
        (cons, true),
        (number, true),
        (storage, true),
        (Word::pointer(number.address(), LowTag::Function), true),
    ] {
        for slot in [0, 700, SLOTS - 1] {
            for (object, link) in [(storage, None), (holder, Some(STORAGE))] {
                take_cards(&heap);
                heap.barrier(storage, slot);
                let recorded = take_cards(&heap);
                assert!(!recorded.is_empty());

                let stored = store(&mut thread, object, link, Some(slot), value);
                assert_eq!(stored, Some(()));
                assert_eq!(read(&mut thread, object, link, slot), Some(value));
                assert_eq!(payload_word(&heap, storage, slot), Some(value));
                let expected = if refers { recorded } else { HashSet::new() };
                assert_eq!(take_cards(&heap), expected, "{value:?} in {slot}");
            }
        }
    }
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_minor_collection_keeps_young_objects_that_only_a_followed_store_reaches()
-> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let (holder, storage) = holder_and_storage(&heap, &mut thread)?;
    let link = Some(STORAGE);

    let cons = heap.alloc_cons(&mut thread, Word::fixnum(41), Word::NIL)?;
    let number = heap.alloc(&mut thread, NUMBER, 2)?;
    assert!(heap.write_word(number, 0, Word::from_bits(0x5a5a)));
    take_cards(&heap);
    for (slot, value) in [(0, cons), (SLOTS - 1, number)] {
        let stored = store(&mut thread, holder, link, Some(slot), value);
        assert_eq!(stored, Some(()));
    }
    // An immediate beside a reference must not disturb its card.
    let beside = store(&mut thread, holder, link, Some(1), Word::fixnum(7));
    assert_eq!(beside, Some(()));
    collect_minor(&heap, &mut thread);

    let moved = payload_word(&heap, storage, 0);
    assert_ne!(moved, Some(cons), "moved");
    let car = moved.and_then(|cons| heap.read_word(cons, 0));
    assert_eq!(car, Some(Word::fixnum(41)));
    let kept = payload_word(&heap, storage, SLOTS - 1);
    assert_ne!(kept, Some(number), "moved");
    let bits = kept.and_then(|number| payload_word(&heap, number, 0));
    assert_eq!(bits, Some(Word::from_bits(0x5a5a)));
    assert_eq!(payload_word(&heap, storage, 1), Some(Word::fixnum(7)));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn an_immediate_that_replaces_a_young_reference_survives_and_frees_it()
-> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let (holder, storage) = holder_and_storage(&heap, &mut thread)?;
    let cons = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    for value in [cons, Word::fixnum(9)] {
        let stored = store(&mut thread, holder, Some(STORAGE), Some(4), value);
        assert_eq!(stored, Some(()));
    }
    collect_minor(&heap, &mut thread);
    assert_eq!(payload_word(&heap, storage, 4), Some(Word::fixnum(9)));
    assert_eq!(heap.forwarded_word(cons), None);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_target_still_in_the_allocation_log_is_found() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    for reads in [false, true] {
        let holder = heap.alloc(&mut thread, VECTOR, 2)?;
        let storage = heap.alloc(&mut thread, VECTOR, 2)?;
        assert!(heap.write_word(holder, STORAGE, storage));
        assert_eq!(Heap::find(&heap.lock_state(), storage), None, "pending");
        if reads {
            let read = read(&mut thread, holder, Some(STORAGE), 0);
            assert!(read.is_some());
        } else {
            let value = Word::fixnum(3);
            let stored = store(&mut thread, holder, Some(STORAGE), Some(0), value);
            assert_eq!(stored, Some(()));
            assert_eq!(payload_word(&heap, storage, 0), Some(value));
        }
    }
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_moved_target_leads_to_its_copy_unless_forwarding_is_strict() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let (holder, storage) = holder_and_storage(&heap, &mut thread)?;
    let copy = heap.alloc_large(&mut thread, VECTOR, SLOTS)?;
    assert!(heap.write_word(copy, 0, Word::fixnum(1)));
    let mut state = heap.lock_state();
    let from = Heap::find(&state, storage).unwrap_or(usize::MAX);
    let to = Heap::find(&state, copy);
    assert!(to.is_some());
    state.objects[from].alive = false;
    state.objects[from].forwarded_to = to;
    drop(state);

    let link = Some(STORAGE);
    let first = Some(Word::fixnum(1));
    assert_eq!(read(&mut thread, holder, link, 0), first);
    let second = Word::fixnum(2);
    assert_eq!(store(&mut thread, holder, link, Some(0), second), Some(()));
    assert_eq!(payload_word(&heap, copy, 0), Some(second));

    heap.set_strict_forwarding(true);
    assert_eq!(read(&mut thread, holder, link, 0), None);
    let third = Word::fixnum(3);
    assert_eq!(store(&mut thread, holder, link, Some(0), third), None);
    assert_eq!(payload_word(&heap, copy, 0), Some(second));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn an_object_that_starts_a_page_is_found_as_any_other() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let mut words = vec![
        heap.alloc_large(&mut thread, VECTOR, SLOTS)?,
        heap.alloc_large(&mut thread, VECTOR, SLOTS)?,
        Word::fixnum(0),
        Word::NIL,
        Word::pointer(0, LowTag::OtherPointer),
        Word::pointer(usize::MAX & !0xf, LowTag::OtherPointer),
    ];
    // Enough objects of either kind to start several pages.
    for _ in 0..SLOTS {
        words.push(heap.alloc(&mut thread, NUMBER, 7)?);
        words.push(heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?);
    }
    let untagged = words.clone();
    for tag in [LowTag::Function, LowTag::Instance] {
        let retagged = |word: &Word| Word::pointer(word.address(), tag);
        words.extend(untagged.iter().map(retagged));
    }

    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let compare = |state: &mut State| {
        let mut first = 0;
        for &word in &words {
            let found = heap.find_for_mutator(state, word);
            assert_eq!(heap.find_followed(state, word), found, "{word:?}");
            if let Some(index) = Heap::find_first_on_page(state, word) {
                assert_eq!(Some(index), found, "{word:?}");
                first += 1;
            }
        }
        first
    };
    assert!(compare(&mut state) > 2, "small objects start pages too");

    let [moved, copy] = [words[0], words[1]].map(|word| Heap::find(&state, word));
    let moved = moved.unwrap_or(usize::MAX);
    state.objects[moved].forwarded_to = copy;
    for (alive, strict) in [(true, false), (false, false), (false, true)] {
        state.objects[moved].alive = alive;
        heap.set_strict_forwarding(strict);
        assert_eq!(Heap::find_first_on_page(&state, words[0]), None);
        compare(&mut state);
    }
    state.objects[moved].forwarded_to = None;
    assert_eq!(heap.find_followed(&mut state, words[0]), None, "dead");

    // The next object must not answer for one that left the start of its page.
    let starts_page = |word: &&Word| Heap::find_first_on_page(&state, **word).is_some();
    let small = words.iter().skip(2).find(starts_page).copied();
    let small = small.unwrap_or(Word::NIL);
    let index = Heap::find(&state, small);
    let mut pages = state.pages.iter_mut();
    let page = pages.find(|page| page.object_starts.first().map(|start| start.1) == index);
    if let Some(page) = page {
        assert!(page.object_starts.len() > 1);
        page.object_starts.remove(0);
        page.rebuild_object_start_bitmap();
    }
    assert!(index.is_some());
    assert_eq!(Heap::find_first_on_page(&state, small), None);
    compare(&mut state);
    drop(state);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_target_or_slot_that_is_not_there_reads_and_stores_nothing() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = crate::OwnedThread::new(Thread::new());
    register(&heap, &mut thread)?;
    let (holder, storage) = holder_and_storage(&heap, &mut thread)?;
    let cons = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let (to_cons, to_fixnum, to_number) = (2, 3, 4);
    let number = heap.alloc(&mut thread, NUMBER, 2)?;
    for (slot, value) in [
        (to_cons, cons),
        (to_fixnum, Word::fixnum(1)),
        (to_number, number),
    ] {
        assert!(heap.write_word(holder, slot, value));
    }
    take_cards(&heap);

    for (object, link, slot) in [
        (cons, None, 0),
        (Word::fixnum(1), None, 0),
        (storage, None, SLOTS),
        (storage, None, usize::MAX),
        (holder, Some(SLOTS), 0),
        (holder, Some(to_cons), 0),
        (holder, Some(to_fixnum), 0),
        (holder, Some(to_number), 0),
        (holder, Some(STORAGE), SLOTS),
        (holder, Some(STORAGE), usize::MAX),
    ] {
        assert_eq!(read(&mut thread, object, link, slot), None, "{link:?}");
        let stored = store(&mut thread, object, link, Some(slot), cons);
        assert_eq!(stored, None, "{link:?} {slot}");
    }
    let unchosen = store(&mut thread, holder, Some(STORAGE), None, cons);
    assert_eq!(unchosen, None);
    let mut stranger = crate::OwnedThread::new(Thread::new());
    assert_eq!(read(&mut stranger, storage, None, 0), None);
    assert_eq!(store(&mut stranger, storage, None, Some(0), cons), None);

    assert!(take_cards(&heap).is_empty());
    assert_eq!(heap.read_word(cons, 0), Some(Word::NIL));
    assert_ne!(payload_word(&heap, storage, 0), Some(cons));

    let mut state = heap.lock_state();
    let index = Heap::find(&state, storage).unwrap_or(usize::MAX);
    state.objects[index].words.retire();
    drop(state);
    for (object, link) in [(storage, None), (holder, Some(STORAGE))] {
        assert_eq!(read(&mut thread, object, link, 0), None, "retired");
        assert_eq!(store(&mut thread, object, link, Some(0), cons), None);
    }
    heap.unregister_thread(&thread);
    Ok(())
}
