//! Collections by one thread while others allocate keep every reference intact.

use crate::heap::Heap;
use crate::{HeapConfig, ReferenceLayout, StorageCondition, Thread, TypeTag, Word};
use std::cell::Cell;

const TABLE: TypeTag = TypeTag { widetag: 0x30 };
const SLOTS: usize = 64;
const ROUNDS: usize = 3_000;

fn number(value: usize) -> Word {
    Word::fixnum(i64::try_from(value).unwrap_or(-1))
}

/// Store fresh conses that refer back to a table that grows old, collecting
/// often, then check every one the table still holds.
fn churn(heap: &Heap, collect_every: usize) -> Result<(), StorageCondition> {
    let mut thread = Thread::new();
    heap.register_thread(&mut thread)?;
    let table = Cell::new(Word::NIL);
    let token = thread.push_root_cell(&table);
    table.set(heap.alloc(&mut thread, TABLE, SLOTS)?);
    for round in 0..ROUNDS {
        let entry = heap.alloc_cons(&mut thread, number(round), table.get())?;
        assert!(heap.write_word(table.get(), round % SLOTS, entry));
        heap.barrier(table.get(), round % SLOTS + 1);
        if round % collect_every == 0 {
            crate::collect(&mut thread, round % (collect_every * 8) == 0);
        }
    }
    for round in ROUNDS - SLOTS..ROUNDS {
        let entry = heap
            .read_word(table.get(), round % SLOTS + 1)
            .unwrap_or(Word::NIL);
        assert_eq!(heap.read_word(entry, 0), Some(number(round)));
        assert_eq!(heap.read_word(entry, 1), Some(table.get()));
    }
    assert!(thread.pop_root(token));
    heap.unregister_thread(&thread);
    Ok(())
}

#[test]
fn threads_that_collect_and_allocate_keep_references_between_generations() {
    let heap = Heap::new(HeapConfig {
        dynamic_space_size: 32 * 1024 * 1024,
        bytes_considered_between_gcs: 64 * 1024,
    });
    heap.set_strict_forwarding(true);
    let layout = ReferenceLayout {
        reference_words: Vec::new(),
        boxed_from: Some(1),
    };
    assert!(heap.register_layout(TABLE.widetag, layout).is_ok());
    let results = std::thread::scope(|scope| {
        [31, 47, 101]
            .map(|collect_every| {
                let heap = &heap;
                scope.spawn(move || churn(heap, collect_every))
            })
            .map(|worker| worker.join().unwrap_or(Err(StorageCondition::InvalidSize)))
    });
    for result in results {
        assert_eq!(result, Ok(()));
    }
}
