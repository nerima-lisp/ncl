use super::*;

#[path = "tests/code_retirement.rs"]
mod code_retirement;
#[path = "tests/followed_words.rs"]
mod followed_words;
#[path = "tests/forwarding.rs"]
mod forwarding;
#[path = "tests/lookup_paths.rs"]
mod lookup_paths;
#[path = "tests/metadata.rs"]
mod metadata;
#[path = "tests/object_index.rs"]
mod object_index;
#[path = "tests/pages.rs"]
mod pages;
#[path = "tests/word_ranges.rs"]
mod word_ranges;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

#[test]
fn tags_round_trip() {
    let v = Word::fixnum(-42);
    assert_eq!(v.as_fixnum(), Some(-42));
    assert!(Word::NIL.is_list());
    assert_eq!(format!("{v:?}"), "Word(0xffffffffffffffac)");
}

#[cfg(feature = "test-support")]
#[test]
fn conservative_scan_switch_controls_saved_register_pinning() {
    for enabled in [true, false] {
        let heap = Heap::new(HeapConfig::default());
        let mut thread = Thread::new();
        assert_eq!(heap.register_thread(&mut thread), Ok(()));
        heap.set_conservative_scan_for_test(enabled);
        thread.read_only_from(&[]);
        let mut root = heap
            .alloc_cons(&mut thread, Word::fixnum(42), Word::NIL)
            .unwrap_or(Word::NIL);
        assert_ne!(root, Word::NIL);
        let original = root;
        let token = thread.push_root(&mut root);
        thread.callee_saved[0] = original.bits();
        assert_eq!(heap.collect(false), Ok(()));
        if enabled {
            assert_eq!(root, original);
        } else {
            assert_ne!(root, original);
        }
        assert!(thread.pop_root(token));
        heap.unregister_thread(&thread);
    }
}

#[test]
fn allocation_and_limit() {
    let h = Heap::new(HeapConfig {
        dynamic_space_size: 8,
        ..HeapConfig::default()
    });
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    assert!(h.alloc_cons(&mut t, Word::NIL, Word::NIL).is_err());
}

#[test]
fn duplicate_layout_rejected() {
    let h = Heap::new(HeapConfig::default());
    let l = ReferenceLayout {
        reference_words: vec![0],
        boxed_from: None,
    };
    assert!(h.register_layout(9, l.clone()).is_ok());
    assert!(h.register_layout(9, l).is_err());
}

#[test]
fn boxed_tail_layout_moves_every_capture() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    assert!(
        h.register_layout(
            15,
            ReferenceLayout {
                reference_words: vec![1],
                boxed_from: Some(2),
            },
        )
        .is_ok()
    );
    let mut closure = h
        .alloc(&mut t, TypeTag { widetag: 15 }, 3)
        .unwrap_or(Word::NIL);
    let first = h
        .alloc_cons(&mut t, Word::fixnum(1), Word::NIL)
        .unwrap_or(Word::NIL);
    let second = h
        .alloc_cons(&mut t, Word::fixnum(2), Word::NIL)
        .unwrap_or(Word::NIL);
    let third = h
        .alloc_cons(&mut t, Word::fixnum(3), Word::NIL)
        .unwrap_or(Word::NIL);
    h.write_words(closure, &[(1, first), (2, second), (3, third)]);
    let token = t.push_root(&mut closure);
    assert_eq!(h.collect(false), Ok(()));
    let state = h.lock_state();
    let index = Heap::find(&state, closure).unwrap_or(usize::MAX);
    for slot in 1..=3 {
        let captured = Word::from_bits(state.objects[index].words[slot]);
        assert!(Heap::find(&state, captured).is_some());
    }
    drop(state);
    assert!(t.pop_root(token));
}

#[test]
fn roots_are_lifo() {
    let mut t = Thread::new();
    let mut v = Word::NIL;
    let token = t.push_root(&mut v);
    assert!(t.pop_root(token));
}

#[test]
fn strict_forwarding_rejects_stale_mutator_words() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    assert!(
        h.register_layout(
            12,
            ReferenceLayout {
                reference_words: Vec::new(),
                boxed_from: None,
            },
        )
        .is_ok()
    );
    let mut value = h
        .alloc(&mut t, TypeTag { widetag: 12 }, 1)
        .unwrap_or(Word::NIL);
    let stale = value;
    let token = t.push_root(&mut value);
    assert_eq!(h.collect(true), Ok(()));
    assert_ne!(stale, value);
    assert!(h.read_word(stale, 0).is_some());
    h.set_strict_forwarding(true);
    assert!(h.read_word(stale, 0).is_none());
    assert!(!h.write_word(stale, 0, Word::fixnum(1)));
    assert!(h.read_word(value, 0).is_some());
    h.set_strict_forwarding(false);
    assert!(h.read_word(stale, 0).is_some());
    assert!(t.pop_root(token));
}

#[test]
fn nursery_chain_is_copied_and_relinked() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let mut root = Word::NIL;
    for value in 0..10_000 {
        root = h
            .alloc_cons(&mut t, Word::fixnum(value), root)
            .unwrap_or(Word::NIL);
    }
    let old = root;
    let token = t.push_root(&mut root);
    t.callee_saved = [0; 16];
    t.stack_bounds = None;
    t.conservative_roots.clear();
    assert_eq!(h.collect(false), Ok(()));
    assert_ne!(root, old);
    let mut cursor = root;
    for value in (0..10_000).rev() {
        let index = Heap::find(&h.lock_state(), cursor).unwrap_or(usize::MAX);
        let state = h.lock_state();
        assert_eq!(
            Word::from_bits(state.objects[index].words[0]),
            Word::fixnum(value)
        );
        cursor = Word::from_bits(state.objects[index].words[1]);
    }
    assert_eq!(cursor, Word::NIL);
    assert!(t.pop_root(token));
}

#[test]
fn duplicate_roots_share_one_copy() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let value = h
        .alloc_cons(&mut t, Word::fixnum(1), Word::NIL)
        .unwrap_or(Word::NIL);
    let mut first = value;
    let mut second = value;
    let first_token = t.push_root(&mut first);
    let second_token = t.push_root(&mut second);
    assert_eq!(h.collect(false), Ok(()));
    assert_eq!(first, second);
    assert!(t.pop_root(second_token));
    assert!(t.pop_root(first_token));
}

#[test]
fn unreachable_nursery_is_reclaimed_and_raw_layout_words_are_unchanged() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    assert!(
        h.register_layout(
            9,
            ReferenceLayout {
                reference_words: vec![1],
                boxed_from: None,
            },
        )
        .is_ok()
    );
    let mut live = h
        .alloc(&mut t, TypeTag { widetag: 9 }, 2)
        .unwrap_or(Word::NIL);
    let child = h
        .alloc_cons(&mut t, Word::fixnum(7), Word::NIL)
        .unwrap_or(Word::NIL);
    let _garbage = h
        .alloc_cons(&mut t, Word::fixnum(8), Word::NIL)
        .unwrap_or(Word::NIL);
    h.write_words(live, &[(1, child), (2, Word::fixnum(0x1234))]);
    let raw = {
        let state = h.lock_state();
        let index = Heap::find(&state, live).unwrap_or(usize::MAX);
        state.objects[index].words[2]
    };
    let before = h.lock_state().used;
    let token = t.push_root(&mut live);
    assert_eq!(h.collect(false), Ok(()));
    let state = h.lock_state();
    let index = Heap::find(&state, live).unwrap_or(usize::MAX);
    assert_eq!(state.objects[index].words[2], raw);
    assert!(state.used < before);
    drop(state);
    assert!(t.pop_root(token));
}

#[test]
fn aging_promotes_after_two_minor_collections() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let mut value = h
        .alloc_cons(&mut t, Word::fixnum(1), Word::NIL)
        .unwrap_or(Word::NIL);
    let token = t.push_root(&mut value);
    assert_eq!(h.collect(false), Ok(()));
    let state = h.lock_state();
    assert_eq!(
        state.objects[Heap::find(&state, value).unwrap_or(usize::MAX)].generation,
        1
    );
    drop(state);
    assert_eq!(h.collect(false), Ok(()));
    let state = h.lock_state();
    assert_eq!(
        state.objects[Heap::find(&state, value).unwrap_or(usize::MAX)].generation,
        2
    );
    assert!(t.pop_root(token));
}

#[test]
fn weak_value_clears_and_finalizer_runs_once() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn callback(_: Word) {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }
    CALLS.store(0, Ordering::SeqCst);
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    assert!(
        h.register_layout(
            14,
            ReferenceLayout {
                reference_words: vec![1],
                boxed_from: None,
            }
        )
        .is_ok()
    );
    let mut weak = h
        .alloc(&mut t, TypeTag { widetag: 14 }, 1)
        .unwrap_or(Word::NIL);
    let referent = h
        .alloc_cons(&mut t, Word::fixnum(7), Word::NIL)
        .unwrap_or(Word::NIL);
    h.write_words(weak, &[(1, referent)]);
    let token = t.push_root(&mut weak);
    let _ = crate::make_weak(&t, weak, Weakness::Value);
    assert_eq!(h.collect(false), Ok(()));
    assert_eq!(crate::weak_value(&t, weak), Word::NIL);
    assert!(t.pop_root(token));
    let finalizable = h
        .alloc_cons(&mut t, Word::NIL, Word::NIL)
        .unwrap_or(Word::NIL);
    crate::register_finalizer(&t, finalizable, callback);
    assert_eq!(h.collect(false), Ok(()));
    crate::run_pending_finalizers(&t);
    assert_eq!(h.collect(false), Ok(()));
    crate::run_pending_finalizers(&t);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
}

#[test]
fn stop_the_world_waits_for_mutator_poll() {
    let heap = Arc::new(Heap::new(HeapConfig::default()));
    let mut collector = Thread::new();
    assert_eq!(heap.register_thread(&mut collector), Ok(()));
    let worker_heap = Arc::clone(&heap);
    let worker = thread::spawn(move || {
        let mut thread = Thread::new();
        assert_eq!(worker_heap.register_thread(&mut thread), Ok(()));
        for _ in 0..100 {
            let _ = worker_heap.alloc_cons(&mut thread, Word::NIL, Word::NIL);
            crate::poll_safepoint(&mut thread);
        }
        worker_heap.unregister_thread(&thread);
    });
    crate::collect(&mut collector, false);
    assert!(worker.join().is_ok());
}

#[test]
fn conservative_scan_rejects_interior_and_wrong_tag() {
    let heap = Heap::new(HeapConfig::default());
    let mut thread = Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    let object = heap
        .alloc_cons(&mut thread, Word::NIL, Word::NIL)
        .unwrap_or(Word::NIL);
    crate::publish_conservative_root(
        &mut thread,
        Word::pointer(object.address() + 8, crate::LowTag::List),
    );
    crate::publish_conservative_root(
        &mut thread,
        Word::pointer(object.address(), crate::LowTag::OtherPointer),
    );
    assert_eq!(heap.collect(false), Ok(()));
    let state = heap.lock_state();
    assert!(!state.objects.iter().any(|candidate| candidate.alive));
    drop(state);
}

/// One type for every closure, so that each generic accessor has a single
/// instantiation that takes all of its paths.
type Look = fn(u8, &dyn Fn(usize) -> Option<Word>) -> Option<usize>;

#[test]
fn chosen_words_are_read_and_stored_only_in_a_header_object() {
    let h = Heap::new(HeapConfig::default());
    let mut t = crate::OwnedThread::new(Thread::new());
    let mut unregistered = crate::OwnedThread::new(Thread::new());
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let object = h
        .alloc(&mut t, TypeTag { widetag: 12 }, 2)
        .unwrap_or(Word::NIL);
    let cons = h
        .alloc_cons(&mut t, Word::NIL, Word::NIL)
        .unwrap_or(Word::NIL);
    let value = Word::fixnum(7);
    let second: Look = |_, _| Some(1);
    let none: Look = |_, _| None;
    let far: Look = |_, _| Some(64);
    let last: Look = |_, _| Some(usize::MAX);
    let seen: Look = |widetag, payload| {
        let outside = payload(64).is_none() && payload(usize::MAX).is_none();
        let stored = payload(1).and_then(Word::as_fixnum)?;
        usize::try_from(stored)
            .ok()
            .filter(|_| widetag == 12 && outside)
    };

    assert_eq!(h.store_chosen_word(object, value, second), Some(()));
    assert_eq!(h.with_words(object, seen), Some(Some(7)));
    for choose in [none, far, last] {
        assert_eq!(h.store_chosen_word(object, value, choose), None);
    }
    for other in [cons, Word::fixnum(1)] {
        assert_eq!(h.with_words(other, seen), None);
        assert_eq!(h.store_chosen_word(other, value, second), None);
    }

    let access = crate::ThreadAccess::new(&mut t);
    assert_eq!(access.with_object_words(object, seen), Some(Some(7)));
    let mut access = crate::ThreadAccess::new(&mut t);
    assert_eq!(
        access.store_chosen_object_word(object, value, second),
        Some(())
    );
    let mut access = crate::ThreadAccess::new(&mut unregistered);
    assert_eq!(access.with_object_words(object, seen), None);
    assert_eq!(access.store_chosen_object_word(object, value, second), None);
    h.unregister_thread(&t);
}

#[test]
fn a_conservative_lookup_rejects_a_moved_object_and_a_function_pointer() {
    let h = Heap::new(HeapConfig::default());
    let mut t = Thread::new();
    assert_eq!(h.register_thread(&mut t), Ok(()));
    let closure = h
        .alloc(&mut t, TypeTag { widetag: 9 }, 2)
        .unwrap_or(Word::NIL);
    let function = Word::pointer(closure.address(), crate::LowTag::Function);
    // Publishes the pending allocation, which a conservative lookup cannot see.
    assert_eq!(h.widetag(closure), Some(9));
    let mut state = h.lock_state();
    assert!(Heap::find_conservative(&state, closure).is_some());
    assert_eq!(Heap::find_conservative(&state, function), None);
    let index = Heap::find(&state, closure).unwrap_or(usize::MAX);
    state.objects[index].alive = false;
    state.objects[index].forwarded_to = Some(index);
    assert_eq!(Heap::find_conservative(&state, closure), None);
    state.objects[index].alive = true;
    state.objects[index].forwarded_to = None;
    drop(state);
    h.unregister_thread(&t);
}

#[test]
fn a_thread_registers_only_after_the_requested_stop_ends() {
    let heap = Arc::new(Heap::new(HeapConfig::default()));
    let mut stop_world = heap
        .stop_world
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    stop_world.requested = true;
    drop(stop_world);

    let (registered_sender, registered_receiver) = std::sync::mpsc::channel();
    let worker_heap = Arc::clone(&heap);
    let worker = thread::spawn(move || {
        let mut thread = Thread::new();
        let registered = worker_heap.register_thread(&mut thread);
        registered_sender.send(registered).ok();
        worker_heap.unregister_thread(&thread);
    });
    let timeout = std::time::Duration::from_millis(100);
    assert!(registered_receiver.recv_timeout(timeout).is_err());

    stop_world = heap
        .stop_world
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    stop_world.requested = false;
    drop(stop_world);
    heap.stop_world_ready.notify_all();
    assert_eq!(registered_receiver.recv(), Ok(Ok(())));
    assert!(worker.join().is_ok());
}
