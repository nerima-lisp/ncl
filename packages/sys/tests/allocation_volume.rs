//! Allocation-volume regression test.
use ncl_sys::{
    Heap, HeapConfig, Thread, Word, alloc_cons, pop_root, push_root, read_cons_word,
    register_thread, unregister_thread, write_cons_word,
};
use std::time::Instant;

#[test]
fn allocates_three_million_cons_cells() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    register_thread(&heap, &mut thread)
        .unwrap_or_else(|error| panic!("thread registration: {error:?}"));
    let mut started = Instant::now();
    for index in 0..3_000_000 {
        alloc_cons(&mut thread, &heap, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons allocation: {error:?}"));
        if (index + 1) % 1_000_000 == 0 {
            eprintln!("{} allocations: {:?}", index + 1, started.elapsed());
            started = Instant::now();
        }
    }
    unregister_thread(&thread);
}

#[test]
fn allocates_nine_million_cons_with_a_live_ring() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    register_thread(&heap, &mut thread).unwrap_or_else(|error| panic!("registration: {error:?}"));
    let mut ring_head = Word::NIL;
    let head_root = push_root(&mut thread, &mut ring_head);
    let mut tail = Word::NIL;
    let tail_root = push_root(&mut thread, &mut tail);
    for index in 0..50_000 {
        ring_head = alloc_cons(&mut thread, &heap, Word::NIL, ring_head)
            .unwrap_or_else(|error| panic!("ring allocation: {error:?}"));
        if index == 0 {
            tail = ring_head;
        }
    }
    assert!(write_cons_word(&mut thread, tail, 1, ring_head));
    let started = Instant::now();
    for index in 0..9_000_000 {
        alloc_cons(&mut thread, &heap, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons allocation: {error:?}"));
        if (index + 1) % 1_000_000 == 0 {
            eprintln!("{} allocations: {:?}", index + 1, started.elapsed());
        }
    }
    let mut cursor = ring_head;
    for _ in 0..50_000 {
        cursor = read_cons_word(&thread, cursor, 1)
            .unwrap_or_else(|| panic!("ring link must remain readable"));
    }
    assert_eq!(cursor, ring_head);
    assert!(pop_root(&mut thread, tail_root));
    assert!(pop_root(&mut thread, head_root));
    unregister_thread(&thread);
}
