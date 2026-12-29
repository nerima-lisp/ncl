use ncl_sys::{
    Heap, HeapConfig, LowTag, StorageCondition, Thread, TypeTag, Word, alloc, alloc_cons,
    read_cdr_car, register_thread, unregister_thread,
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
    let record = alloc(&mut thread, &heap, TypeTag { widetag: 0x55 }, 0)?;
    let invalid_cons = Word::pointer(record.address(), LowTag::List);
    assert_eq!(read_cdr_car(&thread, invalid_cons), None);
    unregister_thread(&thread);
    Ok(())
}
