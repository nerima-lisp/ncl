//! Heap root batch registration and removal tests.

use ncl_sys::{
    Heap, HeapConfig, HeapRootError, Thread, Word, alloc_cons, collect, read_cons_word,
    register_thread, unregister_thread,
};

#[test]
fn batch_roots_survive_collection_and_reject_stale_and_foreign_tokens() {
    let heap = Heap::new(HeapConfig::default());
    let other = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert!(register_thread(&heap, &mut thread).is_ok());
    let mut words = [
        alloc_cons(&mut thread, &heap, Word::fixnum(1), Word::NIL).expect("first cons"),
        alloc_cons(&mut thread, &heap, Word::fixnum(2), Word::NIL).expect("second cons"),
    ];
    let tokens = heap.push_roots(&mut words);
    assert_eq!(tokens.len(), 2);
    collect(&mut thread, true);
    assert_eq!(read_cons_word(&thread, words[0], 0), Some(Word::fixnum(1)));
    assert_eq!(read_cons_word(&thread, words[1], 0), Some(Word::fixnum(2)));
    assert_eq!(
        other.unregister_roots(&tokens),
        Err(HeapRootError::InvalidToken)
    );
    assert_eq!(heap.unregister_root(tokens[0]), Ok(()));
    assert_eq!(
        heap.unregister_roots(&tokens),
        Err(HeapRootError::InvalidToken)
    );
    assert_eq!(
        heap.unregister_root(tokens[1]),
        Err(HeapRootError::InvalidToken)
    );
    let mut replacement = [Word::TRUE];
    let replacement_tokens = heap.push_roots(&mut replacement);
    assert_eq!(
        heap.unregister_roots(&tokens),
        Err(HeapRootError::InvalidToken)
    );
    assert_eq!(heap.unregister_roots(&replacement_tokens), Ok(()));
    assert!(heap.push_roots(&mut []).is_empty());
    assert_eq!(heap.unregister_roots(&[]), Ok(()));
    unregister_thread(&thread);
}
