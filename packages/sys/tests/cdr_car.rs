//! Integration tests for validated paired cons reads.

use ncl_sys::{
    Heap, HeapConfig, LowTag, StorageCondition, Thread, TypeTag, Word, alloc, alloc_cons, pop_root,
    push_root, read_cdr_car, register_thread, unregister_thread, write_cons_word,
};

#[test]
fn cdr_car_rejects_unregistered_threads_and_missing_slots() -> Result<(), StorageCondition> {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    register_thread(&heap, &mut thread)?;
    let list = alloc_cons(&mut thread, &heap, Word::fixnum(7), Word::NIL)?;
    assert_eq!(
        read_cdr_car(&thread, list),
        Some((Word::NIL, Some(Word::NIL)))
    );
    let unregistered = Thread::new();
    assert_eq!(read_cdr_car(&unregistered, list), None);
    let mut value_cell = alloc_cons(&mut thread, &heap, Word::fixnum(11), Word::NIL)?;
    let token = push_root(&mut thread, &mut value_cell);
    let pair = alloc_cons(&mut thread, &heap, Word::NIL, value_cell)?;
    assert_eq!(
        read_cdr_car(&thread, pair),
        Some((value_cell, Some(Word::fixnum(11))))
    );
    assert!(pop_root(&mut thread, token));
    assert!(write_cons_word(&mut thread, pair, 1, Word::fixnum(3)));
    assert_eq!(read_cdr_car(&thread, pair), Some((Word::fixnum(3), None)));
    let invalid = Word::pointer(1_usize << 36, LowTag::List);
    assert!(write_cons_word(&mut thread, pair, 1, invalid));
    assert_eq!(read_cdr_car(&thread, pair), Some((invalid, None)));
    assert_eq!(read_cdr_car(&thread, invalid), None);
    let record = alloc(&mut thread, &heap, TypeTag { widetag: 0x55 }, 0)?;
    let invalid_cons = Word::pointer(record.address(), LowTag::List);
    assert_eq!(read_cdr_car(&thread, invalid_cons), None);
    unregister_thread(&thread);
    Ok(())
}
