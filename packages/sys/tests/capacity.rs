//! The default collection policy must keep free pages for survivors.

use ncl_sys::{
    Heap, HeapConfig, StorageCondition, Thread, Word, alloc_cons, poll_safepoint, register_thread,
    unregister_thread,
};
use std::cell::Cell;

const CONSES_PER_MEBIBYTE: usize = 1024 * 1024 / 16;
const KEEP_EVERY: usize = 256;

/// Build `dense_mebibytes` of live conses, then allocate `churn_mebibytes` while
/// keeping one cons in `KEEP_EVERY`, so survivors are spread over every page.
fn churn(
    heap: &Heap,
    dense_mebibytes: usize,
    churn_mebibytes: usize,
) -> Result<(), StorageCondition> {
    let mut thread = Thread::new();
    register_thread(heap, &mut thread)?;
    let dense = Cell::new(Word::NIL);
    let dense_token = thread.push_root_cell(&dense);
    let kept = Cell::new(Word::NIL);
    let kept_token = thread.push_root_cell(&kept);

    let dense_count = dense_mebibytes * CONSES_PER_MEBIBYTE;
    let total = dense_count + churn_mebibytes * CONSES_PER_MEBIBYTE;
    let result = (0..total).try_for_each(|index| {
        let list = if index < dense_count { &dense } else { &kept };
        let keep = index < dense_count || index % KEEP_EVERY == 0;
        let tail = if keep { list.get() } else { Word::NIL };
        let cons = alloc_cons(&mut thread, heap, Word::NIL, tail)?;
        if keep {
            list.set(cons);
        }
        poll_safepoint(&mut thread);
        Ok(())
    });

    assert!(thread.pop_root(kept_token));
    assert!(thread.pop_root(dense_token));
    unregister_thread(&thread);
    result
}

#[test]
fn a_mostly_live_heap_keeps_allocating_under_the_default_policy() {
    let heap = Heap::new(HeapConfig::default());
    assert_eq!(churn(&heap, 52, 64), Ok(()));
}

#[test]
fn many_allocating_threads_share_the_default_heap() {
    for threads in [5, 8, 16] {
        let heap = Heap::new(HeapConfig::default());
        let results: Vec<_> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| scope.spawn(|| churn(&heap, 0, 256 / threads)))
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap_or_else(|_| panic!("worker panicked")))
                .collect()
        });
        assert_eq!(results, vec![Ok(()); threads], "{threads} threads");
    }
}
