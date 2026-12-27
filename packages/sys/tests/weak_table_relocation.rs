//! A live object whose word 2 happens to be a fixnum must not be taken for a
//! weak hash table during relocation.
//!
//! The regression drives the same collect path as generated code: a captured
//! native frame, `enter_native`, a minor collection, and `leave_native`. A
//! rooted function object is the only object that has to move; the rooted
//! symbol and vector keep their identity, so any pinned conservative stack
//! word that keeps the function object in place would hide the defect. All
//! three words live in heap boxes so they are not left on this thread's stack.

use ncl_sys::{
    CodeObjectMetadata, Heap, HeapConfig, ReferenceLayout, SafepointMap, TypeTag, Word, alloc,
    alloc_code, publish_code, push_heap_root, read_object_word, register_code, register_layout,
    register_thread, unregister_thread, write_object_word,
};
use std::ptr::NonNull as StdNonNull;

const FUNCTION_WIDETAG: u8 = 9;
const SYMBOL_WIDETAG: u8 = 1;
const VECTOR_WIDETAG: u8 = 3;

fn frame_safepoint_map() -> SafepointMap {
    let mut bytes = vec![0; 16];
    bytes[4..6].copy_from_slice(&5_u16.to_le_bytes());
    bytes[6..8].copy_from_slice(&5_u16.to_le_bytes());
    bytes[8..10].copy_from_slice(&5_u16.to_le_bytes());
    bytes.push(0b0001_0100);
    SafepointMap::decode(&bytes, 1).unwrap_or_else(|error| panic!("safepoint map: {error:?}"))
}

/// Collect through a captured native frame, exactly as a generated safepoint
/// poll does.
fn collect_at_safepoint(thread: &mut ncl_sys::Thread) {
    let mut code = alloc_code(16).unwrap_or_else(|error| panic!("code allocation: {error:?}"));
    publish_code(&mut code).unwrap_or_else(|error| panic!("code publication: {error:?}"));
    let metadata = CodeObjectMetadata {
        entry_offset: 0,
        size: code.len(),
        frame_words: 5,
        function_name: "weak-table-relocation".to_owned(),
        source_locations: Vec::new(),
        constant_slots: Vec::new(),
        safepoint_map: frame_safepoint_map(),
        debug_table: Vec::new(),
    };
    register_code(thread, &code, metadata)
        .unwrap_or_else(|error| panic!("code metadata: {error:?}"));
    let mut storage = [Word::NIL; 8];
    // A five-word frame reads indices 3..=6 at and above the base and index 4
    // one word below it, all inside this eight-word allocation.
    let frame = storage[3..].as_mut_ptr();
    thread.request_poll();
    // SAFETY: `thread` is registered with the heap for the duration of the test
    // and `frame` describes a readable five-word frame at the registered map.
    unsafe {
        ncl_sys::native_safepoint(
            StdNonNull::from(&mut *thread),
            frame.cast::<u8>(),
            code.address(),
        );
    }
}

#[test]
fn a_non_table_object_does_not_hide_its_word_twelve_from_relocation() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = ncl_sys::OwnedThread::new(ncl_sys::Thread::new());
    register_thread(&heap, &mut thread).unwrap_or_else(|error| panic!("register: {error:?}"));
    // Relocation is the subject; the conservative stack scan would pin the
    // fixture words that live in this test's frames.
    #[cfg(feature = "test-support")]
    ncl_sys::ThreadAccess::new(&mut thread).set_conservative_scan_for_test(false);

    register_layout(
        &heap,
        SYMBOL_WIDETAG,
        ReferenceLayout {
            reference_words: vec![2],
            boxed_from: None,
        },
    )
    .unwrap_or_else(|error| panic!("symbol layout: {error:?}"));
    register_layout(
        &heap,
        VECTOR_WIDETAG,
        ReferenceLayout {
            reference_words: vec![2, 12],
            boxed_from: None,
        },
    )
    .unwrap_or_else(|error| panic!("vector layout: {error:?}"));

    let mut function = Box::new(
        alloc(
            &mut thread,
            &heap,
            TypeTag {
                widetag: FUNCTION_WIDETAG,
            },
            2,
        )
        .unwrap_or_else(|error| panic!("function allocation: {error:?}")),
    );
    let mut symbol = Box::new(
        alloc(
            &mut thread,
            &heap,
            TypeTag {
                widetag: SYMBOL_WIDETAG,
            },
            8,
        )
        .unwrap_or_else(|error| panic!("symbol allocation: {error:?}")),
    );
    let mut vector = Box::new(
        alloc(
            &mut thread,
            &heap,
            TypeTag {
                widetag: VECTOR_WIDETAG,
            },
            12,
        )
        .unwrap_or_else(|error| panic!("vector allocation: {error:?}")),
    );

    assert!(write_object_word(&mut thread, *symbol, 1, *function));
    // Payload word 1 of a simple vector is element 0: a fixnum in the
    // weakness range. Payload word 11 is element 10 and names the symbol that
    // the collector must not mistake for a weak key/value table.
    assert!(write_object_word(&mut thread, *vector, 1, Word::fixnum(2)));
    assert!(write_object_word(&mut thread, *vector, 11, *symbol));

    let old_function = Box::new(Word::from_bits(function.bits()));
    let function_root = push_heap_root(&heap, &mut function);
    let symbol_root = push_heap_root(&heap, &mut symbol);
    let vector_root = push_heap_root(&heap, &mut vector);

    collect_at_safepoint(&mut thread);

    assert_ne!(
        *function, *old_function,
        "the function object must move for this regression to observe relocation"
    );
    let slot = read_object_word(&thread, *symbol, 1)
        .unwrap_or_else(|| panic!("the symbol function slot must be readable"));
    assert_eq!(
        slot, *function,
        "relocation must not skip the function slot of a symbol reachable only through a non-table object"
    );

    assert!(ncl_sys::pop_heap_root(&heap, vector_root));
    assert!(ncl_sys::pop_heap_root(&heap, symbol_root));
    assert!(ncl_sys::pop_heap_root(&heap, function_root));
    unregister_thread(&thread);
}
