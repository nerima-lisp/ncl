//! Collections by one thread while others allocate keep every reference intact.

use crate::heap::Heap;
use crate::{HeapConfig, ReferenceLayout, StorageCondition, Thread, TypeTag, Word};
use std::cell::Cell;
use std::sync::Barrier;

const TABLE: TypeTag = TypeTag { widetag: 0x30 };
const SLOTS: usize = 64;
const ROUNDS: usize = 3_000;

fn number(value: usize) -> Word {
    Word::fixnum(i64::try_from(value).unwrap_or(-1))
}

/// Store fresh conses that refer back to a table that grows old, collecting
/// often, then count the entries that do not hold what was stored last.
fn churn(
    heap: &Heap,
    thread: &mut Thread,
    collect_every: usize,
) -> Result<usize, StorageCondition> {
    let table = Cell::new(Word::NIL);
    let token = thread.push_root_cell(&table);
    table.set(heap.alloc(thread, TABLE, SLOTS)?);
    let mut wrong = 0;
    for round in 0..ROUNDS {
        let entry = heap.alloc_cons(thread, number(round), table.get())?;
        wrong += usize::from(!heap.write_word(table.get(), round % SLOTS, entry));
        heap.barrier(table.get(), round % SLOTS + 1);
        if round % collect_every == 0 {
            crate::collect(thread, round % (collect_every * 8) == 0);
        }
    }
    for round in ROUNDS - SLOTS..ROUNDS {
        let entry = heap
            .read_word(table.get(), round % SLOTS + 1)
            .unwrap_or(Word::NIL);
        let words = [0, 1].map(|slot| heap.read_word(entry, slot));
        wrong += usize::from(words != [Some(number(round)), Some(table.get())]);
    }
    wrong += usize::from(!thread.pop_root(token));
    Ok(wrong)
}

/// Run `churn` on a registered thread. It stays registered, outside the mutator
/// quorum, until every worker is done, so a failure cannot leave another
/// worker's collection waiting for it.
fn worker(heap: &Heap, done: &Barrier, collect_every: usize) -> Result<usize, StorageCondition> {
    let mut thread = Thread::new();
    let result = heap
        .register_thread(&mut thread)
        .and_then(|()| churn(heap, &mut thread, collect_every));
    thread.enter_native();
    done.wait();
    heap.unregister_thread(&thread);
    result
}

#[test]
fn concurrent_threads_keep_references_between_generations_under_strict_forwarding() {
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
    let done = Barrier::new(3);
    let results = std::thread::scope(|scope| {
        [31, 47, 101]
            .map(|collect_every| {
                let (heap, done) = (&heap, &done);
                scope.spawn(move || worker(heap, done, collect_every))
            })
            .map(|worker| worker.join().unwrap_or(Err(StorageCondition::InvalidSize)))
    });
    for result in results {
        assert_eq!(result, Ok(0));
    }
}
