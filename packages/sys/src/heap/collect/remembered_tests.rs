use super::super::constants::{
    HASH_TABLE_COUNT, HASH_TABLE_FREE_HEAD, HASH_TABLE_HIGH_WATER, HASH_TABLE_INDEX, HASH_TABLE_KV,
    HASH_TABLE_MARKER, HASH_TABLE_WEAKNESS, HASH_TABLE_WIDETAG, VECTOR_DATA,
};
use crate::heap::Heap;
use crate::{HeapConfig, ReferenceLayout, StorageCondition, Thread, TypeTag, Word};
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
        let indices = [parent.get(), child].map(|object| Heap::find(&state, object));
        drop(state);
        indices.map(|index| index.is_some_and(|index| live.contains(index)))
    });
    assert_eq!(reached, [[true, false], [true, true]]);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

const VECTOR: TypeTag = TypeTag { widetag: 30 };
const TABLE: TypeTag = TypeTag {
    widetag: HASH_TABLE_WIDETAG,
};

/// A strict heap that knows the layouts of a hash table and its vectors.
fn strict_heap_with_tables() -> Heap {
    let heap = strict_heap();
    for (tag, first) in [(TABLE, HASH_TABLE_MARKER), (VECTOR, VECTOR_DATA)] {
        let layout = ReferenceLayout {
            reference_words: Vec::new(),
            boxed_from: Some(first),
        };
        assert!(heap.register_layout(tag.widetag, layout).is_ok());
    }
    heap
}

/// Allocate a key-weak table over `entries`, whose first `used` pairs are in use.
fn weak_table(
    heap: &Heap,
    thread: &mut Thread,
    marker: Word,
    entries: Word,
    used: i64,
) -> Result<Word, StorageCondition> {
    let index = heap.alloc(thread, VECTOR, 5)?;
    let positions = [1, 2, 3, 4, 5].map(|slot| (slot, Word::fixnum(4)));
    heap.write_words(index, &positions);
    let table = heap.alloc(thread, TABLE, 13)?;
    for slot in 1..HASH_TABLE_MARKER {
        heap.write_words(table, &[(slot, Word::fixnum(0))]);
    }
    heap.write_words(
        table,
        &[
            (HASH_TABLE_WEAKNESS, Word::fixnum(1)),
            (HASH_TABLE_COUNT, Word::fixnum(used)),
            (HASH_TABLE_FREE_HEAD, Word::fixnum(-1)),
            (HASH_TABLE_HIGH_WATER, Word::fixnum(used)),
            (HASH_TABLE_MARKER, marker),
            (HASH_TABLE_KV, entries),
            (HASH_TABLE_INDEX, index),
        ],
    );
    Ok(table)
}

#[test]
fn unused_weak_entries_name_the_marker_after_it_moves() -> Result<(), StorageCondition> {
    const SLOTS: std::ops::Range<usize> = VECTOR_DATA..VECTOR_DATA + 8;
    let heap = strict_heap_with_tables();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let marker = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let entries = heap.alloc(&mut thread, VECTOR, 9)?;
    heap.write_words(entries, &[(1, Word::fixnum(8))]);
    for slot in SLOTS {
        heap.write_words(entries, &[(slot, marker)]);
    }
    let used = [Word::fixnum(5), Word::fixnum(6)];
    heap.write_words(entries, &[(2, used[0]), (3, used[1])]);
    let table = Cell::new(weak_table(&heap, &mut thread, marker, entries, 1)?);
    let token = thread.push_root_cell(&table);
    thread.read_only_from(&[0; 4]);

    let mut markers = vec![marker];
    for _ in 0..3 {
        assert_eq!(heap.collect(false), Ok(()));
        let current = heap.read_word(table.get(), HASH_TABLE_MARKER);
        let current = current.unwrap_or(Word::NIL);
        let entries = heap.read_word(table.get(), HASH_TABLE_KV);
        let entries = entries.unwrap_or(Word::NIL);
        let words = SLOTS.map(|slot| heap.read_word(entries, slot));
        let expected = used.into_iter().chain([current; 6]).map(Some);
        assert!(words.eq(expected));
        markers.push(current);
    }
    assert_ne!(markers[0], markers[1]);
    assert_ne!(markers[1], markers[2]);
    assert_eq!(markers[2], markers[3]);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn an_old_entry_vector_is_remembered_when_a_young_marker_replaces_a_key()
-> Result<(), StorageCondition> {
    let heap = strict_heap_with_tables();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let key = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let entries = heap.alloc(&mut thread, VECTOR, 3)?;
    heap.write_words(entries, &[(1, Word::fixnum(2)), (2, key)]);
    heap.write_words(entries, &[(3, Word::fixnum(6))]);
    let root = Cell::new(entries);
    let token = thread.push_root_cell(&root);
    thread.read_only_from(&[0; 4]);
    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
    }
    let entries = root.get();
    let marker = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    root.set(weak_table(&heap, &mut thread, marker, entries, 1)?);
    assert_eq!(generation(&heap, entries), Some(2));
    assert!(!is_remembered(&heap, entries));

    for (full, remembered) in [(true, true), (false, false)] {
        assert_eq!(heap.collect(full), Ok(()));
        let marker = heap.read_word(root.get(), HASH_TABLE_MARKER);
        assert_eq!(heap.read_word(entries, VECTOR_DATA), marker);
        assert_eq!(is_remembered(&heap, entries), remembered);
    }
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

/// Allocate a key-weak table with room for one pair, which is free without a
/// `pair`.
fn table_of_one(
    heap: &Heap,
    thread: &mut Thread,
    pair: Option<[Word; 2]>,
) -> Result<Word, StorageCondition> {
    let marker = heap.alloc_cons(thread, Word::NIL, Word::NIL)?;
    let [key, value] = pair.unwrap_or([marker, Word::fixnum(-1)]);
    let entries = heap.alloc(thread, VECTOR, 3)?;
    heap.write_words(entries, &[(1, Word::fixnum(2))]);
    heap.write_words(entries, &[(VECTOR_DATA, key), (VECTOR_DATA + 1, value)]);
    weak_table(heap, thread, marker, entries, 1)
}

fn store(heap: &Heap, object: Word, slot: usize, value: Word) {
    assert!(heap.write_word_at(object, slot, value));
    heap.barrier(object, slot);
}

/// Put a key that nothing else holds into the only pair of `table`.
fn insert_unheld_key(
    heap: &Heap,
    thread: &mut Thread,
    table: Word,
) -> Result<(), StorageCondition> {
    let key = heap.alloc_cons(thread, Word::fixnum(7), Word::NIL)?;
    let entries = heap.read_word(table, HASH_TABLE_KV).unwrap_or(Word::NIL);
    store(heap, entries, VECTOR_DATA, key);
    Ok(())
}

/// The count that one minor collection leaves in a young weak table with an
/// unheld key, when only an old object behind another old one refers to it.
fn count_behind_old_objects() -> Result<Option<Word>, StorageCondition> {
    let heap = strict_heap_with_tables();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let holder = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let outer = Cell::new(heap.alloc_cons(&mut thread, holder, Word::NIL)?);
    let token = thread.push_root_cell(&outer);
    thread.read_only_from(&[0; 4]);
    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
    }
    let holder = heap.read_word(outer.get(), 0).unwrap_or(Word::NIL);
    let table = table_of_one(&heap, &mut thread, None)?;
    store(&heap, holder, 0, table);
    assert_eq!(heap.collect(false), Ok(()));

    let table = heap.read_word(holder, 0).unwrap_or(Word::NIL);
    insert_unheld_key(&heap, &mut thread, table)?;
    assert_eq!(generation(&heap, table), Some(1));
    assert!(!is_remembered(&heap, outer.get()));
    assert_eq!(heap.collect(false), Ok(()));
    let table = heap.read_word(holder, 0).unwrap_or(Word::NIL);
    let count = heap.read_word(table, HASH_TABLE_COUNT);
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(count)
}

#[test]
fn a_young_weak_table_behind_old_objects_always_drops_a_dead_key() -> Result<(), StorageCondition> {
    let mut counts = Vec::new();
    for _ in 0..64 {
        counts.push(count_behind_old_objects()?);
    }
    assert_eq!(counts, [Some(Word::fixnum(0)); 64]);
    Ok(())
}

#[test]
fn a_weak_table_reached_through_a_pending_entry_drops_a_dead_key() -> Result<(), StorageCondition> {
    let heap = strict_heap_with_tables();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let key = Cell::new(heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?);
    let key_token = thread.push_root_cell(&key);
    let inner = table_of_one(&heap, &mut thread, None)?;
    let outer = table_of_one(&heap, &mut thread, Some([key.get(), inner]))?;
    let key_or_value = Word::fixnum(4);
    heap.write_words(outer, &[(HASH_TABLE_WEAKNESS, key_or_value)]);
    let outer = Cell::new(outer);
    let outer_token = thread.push_root_cell(&outer);
    thread.read_only_from(&[0; 4]);
    let inner = || {
        let entries = heap.read_word(outer.get(), HASH_TABLE_KV)?;
        heap.read_word(entries, VECTOR_DATA + 1)
    };
    assert_eq!(heap.collect(false), Ok(()));
    insert_unheld_key(&heap, &mut thread, inner().unwrap_or(Word::NIL))?;
    assert_eq!(heap.collect(false), Ok(()));

    let count = |table| heap.read_word(table, HASH_TABLE_COUNT);
    assert_eq!(count(outer.get()), Some(Word::fixnum(1)));
    assert_eq!(inner().and_then(count), Some(Word::fixnum(0)));
    assert!(thread.pop_root(outer_token));
    assert!(thread.pop_root(key_token));
    heap.unregister_thread(&thread);
    Ok(())
}

fn table_count(heap: &Heap) -> usize {
    let state = heap.lock_state();
    let tables = state
        .objects
        .iter()
        .filter(|object| object.alive && object.widetag == HASH_TABLE_WIDETAG)
        .count();
    drop(state);
    tables
}

#[test]
fn a_dead_young_weak_table_is_freed_before_its_old_entry_vector() -> Result<(), StorageCondition> {
    let heap = strict_heap_with_tables();
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let entries = heap.alloc(&mut thread, VECTOR, 3)?;
    heap.write_words(entries, &[(1, Word::fixnum(2)), (2, Word::fixnum(0))]);
    heap.write_words(entries, &[(3, Word::fixnum(0))]);
    let root = Cell::new(entries);
    let token = thread.push_root_cell(&root);
    thread.read_only_from(&[0; 4]);
    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
    }
    let entries = root.get();
    assert!(thread.pop_root(token));
    let marker = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
    let table = weak_table(&heap, &mut thread, marker, entries, 1)?;
    insert_unheld_key(&heap, &mut thread, table)?;
    assert_eq!(generation(&heap, entries), Some(2));
    assert_eq!(table_count(&heap), 1);

    for _ in 0..2 {
        assert_eq!(heap.collect(false), Ok(()));
        assert_eq!(table_count(&heap), 0);
        let key = heap.read_word(entries, VECTOR_DATA).unwrap_or(Word::NIL);
        assert_eq!(heap.read_word(key, 0), Some(Word::fixnum(7)));
    }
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
