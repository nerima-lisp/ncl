//! Range stores record the same cards as word-by-word stores.

use crate::heap::{CARD_SIZE, Heap};
use crate::{HeapConfig, ReferenceLayout, StorageCondition, Thread, TypeTag, Word};
use std::collections::HashSet;

const VECTOR: TypeTag = TypeTag { widetag: 0x55 };
/// Enough words for a large object, which starts in the old generation.
const SLOTS: usize = 2_000;
const CARD_WORDS: usize = CARD_SIZE / 8;

fn old_vector(heap: &Heap, thread: &mut Thread) -> Result<Word, StorageCondition> {
    let boxed = ReferenceLayout {
        reference_words: Vec::new(),
        boxed_from: Some(1),
    };
    assert!(heap.register_layout(VECTOR.widetag, boxed).is_ok());
    heap.register_thread(thread)?;
    heap.alloc_large(thread, VECTOR, SLOTS)
}

fn take_cards(heap: &Heap) -> HashSet<(usize, usize)> {
    std::mem::take(&mut heap.lock_state().dirty_cards)
}

fn payload(heap: &Heap, object: Word) -> Vec<Option<Word>> {
    heap.with_words(object, |_, word| (0..SLOTS).map(word).collect())
        .unwrap_or_default()
}

#[test]
fn a_range_store_records_the_cards_of_every_word_it_writes() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    let vector = old_vector(&heap, &mut thread)?;
    for (first, count) in [
        (0, 1),
        (0, CARD_WORDS),
        (3, CARD_WORDS),
        (CARD_WORDS - 1, 2),
        (5, 3 * CARD_WORDS + 1),
        (SLOTS - 1, 1),
        (0, SLOTS),
    ] {
        take_cards(&heap);
        for slot in first..first + count {
            assert!(heap.write_word(vector, slot, Word::fixnum(-1)));
            heap.barrier(vector, slot);
        }
        let expected_cards = take_cards(&heap);
        assert!(!expected_cards.is_empty());
        let mut expected = payload(&heap, vector);

        let values = (7..).map(Word::fixnum).take(count).collect::<Vec<_>>();
        expected.splice(first..first + count, values.iter().copied().map(Some));
        assert_eq!(
            heap.store_chosen_words(vector, values.into_iter(), |_, _| Some(first)),
            Some(())
        );

        assert_eq!(take_cards(&heap), expected_cards, "{count} from {first}");
        assert_eq!(payload(&heap, vector), expected, "{count} from {first}");
    }
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_range_store_that_does_not_fit_writes_and_records_nothing() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    let vector = old_vector(&heap, &mut thread)?;
    take_cards(&heap);
    let before = payload(&heap, vector);
    for (object, first) in [
        (vector, Some(SLOTS - 1)),
        (vector, Some(SLOTS + 1)),
        (vector, Some(usize::MAX)),
        (vector, None),
        (Word::fixnum(1), Some(0)),
    ] {
        let values = [Word::TRUE; 2].into_iter();
        assert_eq!(
            heap.store_chosen_words(object, values, |_, _| first),
            None,
            "{first:?}"
        );
    }
    let nothing = std::iter::empty();
    assert_eq!(
        heap.store_chosen_words(vector, nothing, |_, _| Some(0)),
        Some(())
    );

    assert!(take_cards(&heap).is_empty());
    assert_eq!(payload(&heap, vector), before);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_minor_collection_keeps_young_objects_that_only_a_range_store_reaches()
-> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    let vector = old_vector(&heap, &mut thread)?;
    let count = i64::try_from(SLOTS).unwrap_or(0);

    let unrecorded = heap.alloc_cons(&mut thread, Word::fixnum(-1), Word::NIL)?;
    assert!(heap.write_word(vector, 0, unrecorded));
    thread.read_only_from(&[0; 4]);
    assert_eq!(heap.collect(false), Ok(()));
    assert_eq!(
        heap.forwarded_word(unrecorded),
        None,
        "without a card the vector must not keep the cons"
    );

    let mut young = Vec::new();
    for value in 0..count {
        young.push(heap.alloc_cons(&mut thread, Word::fixnum(value), Word::NIL)?);
    }
    assert_eq!(
        heap.store_chosen_words(vector, young.iter().copied(), |_, _| Some(0)),
        Some(())
    );
    thread.read_only_from(&[0; 4]);
    assert_eq!(heap.collect(false), Ok(()));

    let kept = payload(&heap, vector);
    assert_ne!(kept.first(), Some(&young.first().copied()), "moved");
    for (value, word) in (0..count).zip(kept) {
        let car = word.and_then(|cons| heap.read_word(cons, 0));
        assert_eq!(car, Some(Word::fixnum(value)));
    }
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn an_unregistered_thread_stores_no_word_range() {
    let mut thread = Thread::new();
    let values = std::iter::once(Word::NIL);
    assert_eq!(
        thread.store_chosen_object_words(Word::NIL, values, |_, _| Some(0)),
        None
    );
}
