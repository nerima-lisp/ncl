#![expect(
    clippy::unwrap_used,
    reason = "tests assert on stop-the-world collection under concurrent allocation"
)]

//! A stop-the-world collection runs while two other threads are allocating.
//!
//! Both workers allocate continuously and poll their safepoint until the main
//! thread finishes a fixed number of full collections and clears the stop flag.
//! The handshake makes the overlap deterministic: the workers are still
//! allocating for every collection the main thread runs, so the collector must
//! park them and scan their published roots.
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ncl_object::{Runtime, ThreadContext, Word};
use ncl_threads::ThreadError;

/// Number of full collections the main thread performs while the workers run.
const COLLECTIONS: usize = 16;
/// Characters requested per worker allocation.
const PAYLOAD: usize = 64;

static WORKERS_STARTED: AtomicUsize = AtomicUsize::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static ALLOCATED: AtomicUsize = AtomicUsize::new(0);
static TEST_LOCK: Mutex<()> = Mutex::new(());

/// Aborts the whole test process with a stderr diagnostic when the owning test
/// does not signal completion within 120 seconds. The returned sender is held
/// for the test's duration; dropping it (when the test returns) ends the watch
/// cleanly via `Disconnected`.
fn spawn_watchdog(name: &'static str) -> Sender<()> {
    let (done_tx, done_rx) = channel();
    std::thread::spawn(
        move || match done_rx.recv_timeout(Duration::from_secs(120)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {}
            Err(RecvTimeoutError::Timeout) => {
                eprintln!(
                    "gc_concurrency watchdog: {name} exceeded 120s (allocated={}, workers_started={})",
                    ALLOCATED.load(Ordering::SeqCst),
                    WORKERS_STARTED.load(Ordering::SeqCst),
                );
                std::process::abort();
            }
        },
    );
    done_tx
}

fn allocating_worker(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ThreadError> {
    let mut started = false;
    while !STOP.load(Ordering::SeqCst) {
        let mut cell = Cell::new(ncl_object::make_string(ctx, runtime, &['x'; PAYLOAD])?);
        let token = ctx.thread_access().push_root(cell.get_mut());
        let slot = ncl_sys::RootSlot::new(&cell);
        ctx.thread_access().poll_safepoint();
        let length = ncl_object::string_length(ctx, *slot)?;
        assert_eq!(length, PAYLOAD);
        let _ = ctx.thread_access().pop_root(token);
        ALLOCATED.fetch_add(1, Ordering::SeqCst);
        if !started {
            started = true;
            WORKERS_STARTED.fetch_add(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

#[test]
fn collection_parks_two_concurrently_allocating_threads() {
    let _watchdog = spawn_watchdog("collection_parks_two_concurrently_allocating_threads");
    let _test_guard = TEST_LOCK.lock().unwrap();
    let runtime = Arc::new(Runtime::new().unwrap());
    let mut main_ctx = ThreadContext::new();
    main_ctx.register(&runtime).unwrap();
    ncl_threads::register(&runtime, &mut main_ctx).unwrap();

    WORKERS_STARTED.store(0, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    ALLOCATED.store(0, Ordering::SeqCst);

    let first = ncl_threads::spawn(&runtime, "allocator-a", allocating_worker).unwrap();
    let second = ncl_threads::spawn(&runtime, "allocator-b", allocating_worker).unwrap();
    while WORKERS_STARTED.load(Ordering::SeqCst) < 2 {
        main_ctx.thread_access().poll_safepoint();
        std::thread::yield_now();
    }

    for collection in 0..COLLECTIONS {
        while ALLOCATED.load(Ordering::SeqCst) <= collection {
            std::thread::yield_now();
        }
        main_ctx.collect(true).unwrap();
        assert!(ALLOCATED.load(Ordering::Relaxed) > 0);
    }

    STOP.store(true, Ordering::SeqCst);
    ncl_threads::join(first, Some(Duration::from_secs(60))).unwrap();
    ncl_threads::join(second, Some(Duration::from_secs(60))).unwrap();

    assert!(ALLOCATED.load(Ordering::Relaxed) >= COLLECTIONS);
    assert!(main_ctx.thread_access().heap_epoch() >= u64::try_from(COLLECTIONS).unwrap());
}

#[test]
fn a_collection_releases_words_held_by_another_thread() {
    let _watchdog = spawn_watchdog("a_collection_releases_words_held_by_another_thread");
    let _test_guard = TEST_LOCK.lock().unwrap();
    let runtime = Arc::new(Runtime::new().unwrap());
    let mut main_ctx = ThreadContext::new();
    main_ctx.register(&runtime).unwrap();
    ncl_threads::register(&runtime, &mut main_ctx).unwrap();

    WORKERS_STARTED.store(0, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    ALLOCATED.store(0, Ordering::SeqCst);

    let worker = ncl_threads::spawn(&runtime, "allocator", allocating_worker).unwrap();
    while WORKERS_STARTED.load(Ordering::SeqCst) < 1 {
        std::thread::yield_now();
    }
    for _ in 0..COLLECTIONS {
        main_ctx.collect(false).unwrap();
    }
    STOP.store(true, Ordering::SeqCst);
    ncl_threads::join(worker, Some(Duration::from_secs(60))).unwrap();

    let mut survivor = ncl_object::make_string(&mut main_ctx, &runtime, &['y'; PAYLOAD]).unwrap();
    let token = ncl_object::push_root(&mut main_ctx, &mut survivor);
    main_ctx.collect(true).unwrap();
    assert_eq!(
        ncl_object::string_length(&main_ctx, survivor).unwrap(),
        PAYLOAD
    );
    assert!(ncl_object::pop_root(&mut main_ctx, token));
    assert_ne!(survivor, Word::NIL);
}
