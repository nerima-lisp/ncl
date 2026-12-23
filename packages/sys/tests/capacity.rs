//! The default collection policy must keep free pages for survivors.

use ncl_sys::{
    Heap, HeapConfig, StorageCondition, Thread, TypeTag, Word, alloc, alloc_cons, poll_safepoint,
    register_thread, unregister_thread,
};
use std::cell::Cell;

const CONSES_PER_MEBIBYTE: usize = 1024 * 1024 / 16;
const KEEP_EVERY: usize = 256;
/// One object of this many words is 8 KiB and takes a whole 32 KiB page.
const LARGE_WORDS: usize = 1024;

/// What a thread builds and keeps before and during the churn.
#[derive(Clone, Copy, Default)]
struct Load {
    /// Live conses built first.
    dense_mebibytes: usize,
    /// Live large objects built first.
    large_objects: usize,
    /// Conses allocated afterwards, one in `KEEP_EVERY` of them kept.
    churn_mebibytes: usize,
    /// Allocate one unreachable large object every this many conses; 0 for none.
    large_every: usize,
}

fn large(thread: &mut Thread, heap: &Heap) -> Result<Word, StorageCondition> {
    alloc(thread, heap, TypeTag { widetag: 0x55 }, LARGE_WORDS)
}

/// Build the live part of `load`, then churn so survivors are spread over every
/// page.
fn churn(heap: &Heap, load: Load) -> Result<(), StorageCondition> {
    let mut thread = Thread::new();
    register_thread(heap, &mut thread)?;
    let dense = Cell::new(Word::NIL);
    let dense_token = thread.push_root_cell(&dense);
    let kept = Cell::new(Word::NIL);
    let kept_token = thread.push_root_cell(&kept);

    let dense_count = load.dense_mebibytes * CONSES_PER_MEBIBYTE;
    let total = dense_count + load.churn_mebibytes * CONSES_PER_MEBIBYTE;
    let built = (0..load.large_objects).try_for_each(|_| {
        let object = large(&mut thread, heap)?;
        dense.set(alloc_cons(&mut thread, heap, object, dense.get())?);
        poll_safepoint(&mut thread);
        Ok(())
    });
    let result = built.and_then(|()| {
        (0..total).try_for_each(|index| {
            let list = if index < dense_count { &dense } else { &kept };
            let keep = index < dense_count || index % KEEP_EVERY == 0;
            let tail = if keep { list.get() } else { Word::NIL };
            alloc_cons(&mut thread, heap, Word::NIL, tail)
                .and_then(|cons| {
                    if keep {
                        list.set(cons);
                    }
                    if index.checked_rem(load.large_every) == Some(0) {
                        large(&mut thread, heap).map(drop)
                    } else {
                        Ok(())
                    }
                })
                .map(|()| poll_safepoint(&mut thread))
        })
    });

    assert!(thread.pop_root(kept_token));
    assert!(thread.pop_root(dense_token));
    unregister_thread(&thread);
    result
}

#[test]
fn a_mostly_live_heap_keeps_allocating_under_the_default_policy() {
    let heap = Heap::new(HeapConfig::default());
    let load = Load {
        dense_mebibytes: 52,
        churn_mebibytes: 24,
        ..Load::default()
    };
    assert_eq!(churn(&heap, load), Ok(()));
}

/// 1700 large objects hold 13 MiB of bytes on 53 MiB of pages.
#[test]
fn large_objects_are_budgeted_by_the_pages_they_take() {
    let heap = Heap::new(HeapConfig::default());
    let load = Load {
        large_objects: 1700,
        churn_mebibytes: 24,
        ..Load::default()
    };
    assert_eq!(churn(&heap, load), Ok(()));
}

#[test]
fn survivors_beside_large_garbage_do_not_use_up_free_pages() {
    let heap = Heap::new(HeapConfig::default());
    let load = Load {
        large_objects: 1312,
        churn_mebibytes: 32,
        large_every: 16,
        ..Load::default()
    };
    assert_eq!(churn(&heap, load), Ok(()));
}

#[test]
fn many_allocating_threads_share_the_default_heap() {
    for threads in [5, 8, 16] {
        let heap = Heap::new(HeapConfig::default());
        let results: Vec<_> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    let load = Load {
                        churn_mebibytes: 96 / threads,
                        ..Load::default()
                    };
                    let heap = &heap;
                    scope.spawn(move || churn(heap, load))
                })
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap_or_else(|_| panic!("worker panicked")))
                .collect()
        });
        assert_eq!(results, vec![Ok(()); threads], "{threads} threads");
    }
}
