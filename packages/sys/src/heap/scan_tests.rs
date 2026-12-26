use super::Layouts;
use crate::{Heap, HeapConfig, ReferenceLayout, StorageCondition, Thread, TypeTag, Word};

#[test]
fn every_reference_word_is_named_once() -> Result<(), StorageCondition> {
    let layout = |reference_words: &[usize], boxed_from| ReferenceLayout {
        reference_words: reference_words.to_vec(),
        boxed_from,
    };
    let cases: [(u8, ReferenceLayout, &[usize]); 5] = [
        (20, layout(&[], None), &[]),
        (21, layout(&[3, 1, 3], None), &[1, 3]),
        (22, layout(&[], Some(2)), &[2, 3, 4]),
        (23, layout(&[4, 1, 2], Some(3)), &[1, 2, 3, 4]),
        (24, layout(&[1], Some(9)), &[1]),
    ];
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let mut objects = Vec::new();
    for (widetag, layout, expected) in cases {
        assert!(heap.register_layout(widetag, layout).is_ok());
        objects.push((heap.alloc(&mut thread, TypeTag { widetag }, 4)?, expected));
    }
    objects.push((heap.alloc(&mut thread, TypeTag { widetag: 25 }, 4)?, &[]));
    objects.push((heap.alloc_cons(&mut thread, Word::NIL, Word::NIL)?, &[0, 1]));

    let mut state = heap.lock_state();
    assert_eq!(state.flush_pending_allocations(), Ok(()));
    let layouts = Layouts::of(&state);
    for (word, expected) in objects {
        let words = Heap::find(&state, word)
            .and_then(|index| state.objects.get(index))
            .map(|object| layouts.reference_words(object).collect::<Vec<_>>());
        assert_eq!(words.as_deref(), Some(expected));
    }
    drop(state);
    heap.unregister_thread(&thread);
    Ok(())
}
