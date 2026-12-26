use super::super::super::{Heap, HeapConfig, ReferenceLayout, TypeTag, Weakness};
use super::super::LiveSet;
use super::super::constants::{HASH_TABLE_WEAKNESS, HASH_TABLE_WIDETAG};
use super::{
    HASH_TABLE_HIGH_WATER, HASH_TABLE_KV, HASH_TABLE_MARKER, HashMap, Layouts, VECTOR_DATA,
    WeakMarkContext,
};
use crate::{LowTag, StorageCondition, Thread, Word};

#[test]
fn full_collection_clears_weak_value_outside_the_live_set() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    assert!(
        heap.register_layout(
            14,
            ReferenceLayout {
                reference_words: vec![1],
                boxed_from: None,
            },
        )
        .is_ok()
    );
    let weak = heap
        .alloc(&mut thread, TypeTag { widetag: 14 }, 1)
        .unwrap_or(Word::NIL);
    let weak_immediate = heap
        .alloc(&mut thread, TypeTag { widetag: 14 }, 1)
        .unwrap_or(Word::NIL);
    let referent = heap
        .alloc_cons(&mut thread, Word::fixnum(7), Word::NIL)
        .unwrap_or(Word::NIL);
    heap.write_words(weak, &[(1, referent)]);
    heap.make_weak(weak, Weakness::Value);
    heap.write_words(weak_immediate, &[(1, Word::fixnum(12))]);
    heap.make_weak(weak_immediate, Weakness::Value);

    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let weak_index = Heap::find(&state, weak).unwrap_or(usize::MAX);
    let weak_immediate_index = Heap::find(&state, weak_immediate).unwrap_or(usize::MAX);
    let referent_index = Heap::find(&state, referent).unwrap_or(usize::MAX);
    let mut live = LiveSet::new(state.objects.len());
    live.insert(weak_index);
    live.insert(weak_immediate_index);
    Heap::clear_dead_weak_and_collect(&mut state, &live, true);

    assert_eq!(state.objects[weak_index].words[1], Word::NIL.bits());
    assert_eq!(
        state.objects[weak_immediate_index].words[1],
        Word::fixnum(12).bits()
    );
    assert!(!state.objects[referent_index].alive);
    drop(state);
    heap.unregister_thread(&thread);
}

#[test]
fn live_weak_value_tracks_relocated_referent() -> Result<(), String> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    assert!(
        heap.register_layout(
            14,
            ReferenceLayout {
                reference_words: vec![1],
                boxed_from: None,
            },
        )
        .is_ok()
    );
    let weak = heap
        .alloc(&mut thread, TypeTag { widetag: 14 }, 1)
        .unwrap_or(Word::NIL);
    let referent = heap
        .alloc_cons(&mut thread, Word::fixnum(7), Word::NIL)
        .unwrap_or(Word::NIL);
    heap.write_words(weak, &[(1, referent)]);
    heap.make_weak(weak, Weakness::Value);

    let old_referent_address = referent.address();
    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let referent_page = state
        .page_index(old_referent_address)
        .ok_or("referent should have a page")?;
    let weak_index = Heap::find(&state, weak).unwrap_or(usize::MAX);
    let referent_index = Heap::find(&state, referent).unwrap_or(usize::MAX);
    let mut live = LiveSet::new(state.objects.len());
    live.insert(weak_index);
    live.insert(referent_index);
    Heap::move_live_objects(&mut state, &mut live);
    let new_referent_address = Heap::relocated_address(&state, &live, referent)
        .ok_or("live referent should have moved")?;
    assert_ne!(new_referent_address, old_referent_address);
    let weak_index = Heap::find(&state, weak).unwrap_or(usize::MAX);
    let finish = Heap::finish_collection(
        &mut state,
        &[],
        &live,
        true,
        crate::heap::PageRange::decommit_group,
    );
    assert!(finish.decommit_result.is_ok());

    let expected = Word::pointer(new_referent_address, LowTag::List);
    assert_eq!(
        Word::from_bits(state.objects[weak_index].words[1]),
        expected
    );
    state.retire_page_forwardings(referent_page);
    assert!(Heap::find(&state, referent).is_none());
    assert_eq!(
        Word::from_bits(state.objects[weak_index].words[1]),
        expected
    );
    drop(state);
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn a_table_waits_once_however_many_of_its_pairs_are_dead() -> Result<(), StorageCondition> {
    const VECTOR: TypeTag = TypeTag { widetag: 30 };
    const TABLE: TypeTag = TypeTag {
        widetag: HASH_TABLE_WIDETAG,
    };
    let heap = Heap::new(HeapConfig::default());
    for (tag, first) in [(TABLE, HASH_TABLE_MARKER), (VECTOR, VECTOR_DATA)] {
        let layout = ReferenceLayout {
            reference_words: Vec::new(),
            boxed_from: Some(first),
        };
        assert!(heap.register_layout(tag.widetag, layout).is_ok());
    }
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let entries = heap.alloc(&mut thread, VECTOR, 7)?;
    for slot in VECTOR_DATA..VECTOR_DATA + 6 {
        let unheld = heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?;
        heap.write_words(entries, &[(slot, unheld)]);
    }
    let table = heap.alloc(&mut thread, TABLE, 13)?;
    let words = [
        (HASH_TABLE_WEAKNESS, Word::fixnum(4)),
        (HASH_TABLE_HIGH_WATER, Word::fixnum(3)),
        (HASH_TABLE_MARKER, Word::NIL),
        (HASH_TABLE_KV, entries),
    ];
    heap.write_words(table, &words);

    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let table = Heap::find(&state, table).unwrap_or(usize::MAX);
    let mut live = LiveSet::new(state.objects.len());
    let mut pending = Vec::new();
    let mut mark = WeakMarkContext {
        state: &state,
        layouts: &Layouts::of(&state),
        full: true,
        live: &mut live,
        stack: &mut vec![table],
        weak_kv: &mut HashMap::new(),
        pending: &mut pending,
    };
    mark.drain_with(Vec::new());
    drop(state);
    assert_eq!(pending, [table]);
    assert_eq!(live.len(), 2, "only the table and its entry vector");
    heap.unregister_thread(&thread);
    Ok(())
}
