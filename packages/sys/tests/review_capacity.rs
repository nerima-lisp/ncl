use ncl_sys::{
    Heap, HeapConfig, StorageCondition, Thread, Word, alloc_cons, heap_epoch, poll_safepoint,
    read_cons_word, register_thread, unregister_thread,
};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const KEEP_EVERY: usize = 256;
const CONS_BYTES: usize = 16;

struct Outcome {
    kept: usize,
    total: usize,
    error: Option<StorageCondition>,
    dense_built: usize,
    epochs: u64,
}

fn mutate(heap: &Heap, dense_mib: usize, target: usize, stop: &AtomicBool) -> Outcome {
    let mut thread = Thread::new();
    register_thread(heap, &mut thread).unwrap_or_else(|error| panic!("register: {error:?}"));
    let dense = Cell::new(Word::NIL);
    let dense_token = thread.push_root_cell(&dense);
    let head = Cell::new(Word::NIL);
    let head_token = thread.push_root_cell(&head);
    let mut error = None;
    let mut dense_built = 0;

    for _ in 0..(dense_mib << 20) / CONS_BYTES {
        match alloc_cons(&mut thread, heap, Word::NIL, dense.get()) {
            Ok(cell) => dense.set(cell),
            Err(failure) => {
                error = Some(failure);
                break;
            }
        }
        dense_built += 1;
        poll_safepoint(&mut thread);
    }

    let (mut kept, mut total) = (0, 0);
    while error.is_none() && kept < target && !stop.load(Ordering::Relaxed) {
        let keep = total % KEEP_EVERY == 0;
        let cdr = if keep { head.get() } else { Word::NIL };
        match alloc_cons(&mut thread, heap, Word::fixnum(kept as i64), cdr) {
            Ok(cell) => {
                if keep {
                    head.set(cell);
                    kept += 1;
                }
                total += 1;
            }
            Err(failure) => error = Some(failure),
        }
        poll_safepoint(&mut thread);
    }
    if error.is_some() {
        stop.store(true, Ordering::Relaxed);
    }

    let mut cursor = head.get();
    for expected in (0..kept).rev() {
        assert_eq!(
            read_cons_word(&thread, cursor, 0),
            Some(Word::fixnum(expected as i64))
        );
        cursor = read_cons_word(&thread, cursor, 1).unwrap_or(Word::NIL);
    }
    assert_eq!(cursor, Word::NIL);

    let epochs = heap_epoch(&thread);
    assert!(thread.pop_root(head_token));
    assert!(thread.pop_root(dense_token));
    unregister_thread(&thread);
    Outcome {
        kept,
        total,
        error,
        dense_built,
        epochs,
    }
}

fn run(label: &str, interval_mib: usize, threads: usize, dense_mib: usize, kept_total: usize) {
    let heap = Arc::new(Heap::new(HeapConfig {
        bytes_considered_between_gcs: interval_mib << 20,
        ..HeapConfig::default()
    }));
    let stop = Arc::new(AtomicBool::new(false));
    let workers: Vec<_> = (0..threads)
        .map(|_| {
            let heap = Arc::clone(&heap);
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || mutate(&heap, dense_mib, kept_total / threads, &stop))
        })
        .collect();
    let (mut kept, mut total, mut dense, mut epochs) = (0, 0, 0, 0);
    let mut errors = Vec::new();
    for worker in workers {
        let outcome = worker.join().unwrap_or_else(|_| panic!("worker panicked"));
        kept += outcome.kept;
        total += outcome.total;
        dense += outcome.dense_built;
        epochs = epochs.max(outcome.epochs);
        errors.extend(outcome.error);
    }
    println!(
        "RESULT {label} interval={interval_mib}MiB threads={threads} dense={dense_mib}MiB success={} errors={errors:?} dense_built={}MiB churn_retained={}KiB churn_allocated={}MiB epochs={epochs}",
        errors.is_empty(),
        dense * CONS_BYTES >> 20,
        kept * CONS_BYTES / 1024,
        total * CONS_BYTES >> 20
    );
}

#[test]
#[ignore = "capacity probe, run by the probe workflow"]
fn review_capacity() {
    let label = std::env::var("REVIEW_LABEL").unwrap_or_default();
    for threads in [1, 2, 4] {
        for interval in [4, 16] {
            run(&label, interval, threads, 0, 32_768);
        }
    }
    for interval in [4, 16] {
        run(&label, interval, 1, 52, 32_768);
    }
}
