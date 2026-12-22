use super::pages::PageError;
use super::{
    DEFAULT_COLLECTION_INTERVAL, Heap, LARGE_OBJECT, LOW_SPACE_COLLECTION_INTERVAL, PageKind,
    State, StorageCondition, TypeTag,
};
use crate::{Thread, Word};
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, TryLockError};
#[path = "allocation/large.rs"]
mod large;
#[path = "allocation/tlab.rs"]
mod tlab;
use tlab::TlabAttempt;

pub struct SlowPathGuard<'a> {
    heap: &'a Heap,
    guard: Option<MutexGuard<'a, ()>>,
}

pub(super) struct CoordinatedAllocation<'a> {
    pub(super) value: Word,
    _gate: Option<SlowPathGuard<'a>>,
}

impl Drop for SlowPathGuard<'_> {
    fn drop(&mut self) {
        // Pair waiter removal with generation changes so no new collection can
        // count a woken gate waiter before it republishes its snapshot.
        let mut generation = self
            .heap
            .slow_path_generation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.heap.slow_path_gate_waiters.load(Ordering::Relaxed) != 0 {
            let mut stop_world = self
                .heap
                .stop_world
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let crate::stw::StopWorld {
                parked,
                gate_parked,
                ..
            } = &mut *stop_world;
            for pointer in gate_parked.iter() {
                parked.remove(pointer);
            }
            gate_parked.clear();
            self.heap.slow_path_gate_waiters.store(0, Ordering::Relaxed);
            drop(stop_world);
        }
        *generation = generation.wrapping_add(1);
        drop(self.guard.take());
        drop(generation);
        self.heap.slow_path_ready.notify_all();
    }
}

impl Heap {
    pub(crate) fn alloc(
        &self,
        thread: &mut Thread,
        tag: TypeTag,
        words: usize,
    ) -> Result<Word, StorageCondition> {
        let mut thread = thread.enter_lisp_state();
        self.allocate(
            &mut thread,
            PageKind::HeaderObject,
            tag,
            words.checked_add(1).ok_or(StorageCondition::InvalidSize)?,
        )
    }

    pub(crate) fn alloc_large(
        &self,
        thread: &mut Thread,
        tag: TypeTag,
        words: usize,
    ) -> Result<Word, StorageCondition> {
        let mut thread = thread.enter_lisp_state();
        self.allocate(
            &mut thread,
            PageKind::Large,
            tag,
            words.checked_add(1).ok_or(StorageCondition::InvalidSize)?,
        )
    }

    pub(crate) fn alloc_cons(
        &self,
        thread: &mut Thread,
        car: Word,
        cdr: Word,
    ) -> Result<Word, StorageCondition> {
        let mut car = car;
        let mut cdr = cdr;
        let mut thread = thread.enter_lisp_state();
        self.allocate_cons_with_coordinator(&mut thread, &mut car, &mut cdr)
    }

    pub(super) fn allocate_cons_with_coordinator(
        &self,
        thread: &mut Thread,
        car: &mut Word,
        cdr: &mut Word,
    ) -> Result<Word, StorageCondition> {
        self.allocate_cons_with_coordinator_inner(thread, car, cdr)
    }

    fn allocate_cons_with_coordinator_inner(
        &self,
        thread: &mut Thread,
        car: &mut Word,
        cdr: &mut Word,
    ) -> Result<Word, StorageCondition> {
        let first_root = thread.push_root(car);
        let second_root = thread.push_root(cdr);
        let result =
            self.allocate_with_coordinator(thread, PageKind::Cons, TypeTag { widetag: 0 }, 2);
        match result {
            Ok(allocation) => {
                self.write_words(allocation.value, &[(0, *car), (1, *cdr)]);
                let value = allocation.value;
                drop(allocation);
                let _ = thread.pop_root(second_root);
                let _ = thread.pop_root(first_root);
                Ok(value)
            }
            Err(error) => {
                let _ = thread.pop_root(second_root);
                let _ = thread.pop_root(first_root);
                Err(error)
            }
        }
    }

    fn allocate(
        &self,
        thread: &mut Thread,
        kind: PageKind,
        tag: TypeTag,
        words: usize,
    ) -> Result<Word, StorageCondition> {
        self.allocate_with_coordinator(thread, kind, tag, words)
            .map(|allocation| allocation.value)
    }

    pub(super) fn allocate_with_coordinator(
        &self,
        thread: &mut Thread,
        kind: PageKind,
        tag: TypeTag,
        words: usize,
    ) -> Result<CoordinatedAllocation<'_>, StorageCondition> {
        let bytes = self.validate_allocation(thread, words)?;
        if !self.pending_page_error.load(Ordering::Acquire)
            && thread.native_state() == crate::NativeState::Lisp
            && !self.collection_due(thread, bytes)
        {
            match self.allocate_fast(thread, kind, tag, words, false) {
                Ok(TlabAttempt::Allocated(value)) => {
                    #[cfg(feature = "test-support")]
                    self.record_successful_allocation_for_test();
                    return Ok(CoordinatedAllocation { value, _gate: None });
                }
                Ok(TlabAttempt::NeedsRefill | TlabAttempt::LogFull)
                | Err(StorageCondition::CapacityExceeded) => {}
                Err(error) => return Err(error),
            }
        }

        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        let stack_scan_start = Some(crate::thread::stack::current_stack_pointer());
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let stack_scan_start = None;
        let gate = self.acquire_slow_path_gate(thread, stack_scan_start);
        if self.pending_page_error.load(Ordering::Acquire)
            && self.take_pending_page_error().is_some()
        {
            return Err(StorageCondition::PageOperationFailed);
        }
        let allocation = self.allocate_after_gate(thread, kind, tag, words, bytes);
        if self.pending_page_error.load(Ordering::Acquire)
            && self.take_pending_page_error().is_some()
        {
            return Err(StorageCondition::PageOperationFailed);
        }
        let value = allocation?;
        #[cfg(feature = "test-support")]
        self.record_successful_allocation_for_test();
        Ok(CoordinatedAllocation {
            value,
            _gate: Some(gate),
        })
    }

    /// Whether this thread must collect before allocating `bytes`.
    ///
    /// The per-thread debt alone does not bound the heap, so near exhaustion the
    /// volume allocated by all threads also triggers a collection. Intervals
    /// above the default ask to collect less often and are left as configured.
    fn collection_due(&self, thread: &Thread, bytes: usize) -> bool {
        let interval = self.config.bytes_considered_between_gcs;
        let over_debt = thread
            .bytes_cons
            .checked_add(bytes)
            .is_none_or(|debt| debt > interval);
        if over_debt || interval > DEFAULT_COLLECTION_INTERVAL {
            return over_debt;
        }
        let available = self.available_bytes.load(Ordering::Acquire);
        available < DEFAULT_COLLECTION_INTERVAL
            && self
                .available_bytes_after_collection
                .load(Ordering::Acquire)
                .saturating_sub(available)
                > LOW_SPACE_COLLECTION_INTERVAL
    }

    fn validate_allocation(
        &self,
        thread: &Thread,
        words: usize,
    ) -> Result<usize, StorageCondition> {
        if words == 0 || words > (1 << 20) {
            return Err(StorageCondition::InvalidSize);
        }
        if thread.heap != Some(self) {
            return Err(StorageCondition::ThreadNotRegistered);
        }
        #[cfg(feature = "test-support")]
        if self
            .fail_allocation_after_for_test
            .compare_exchange(0, usize::MAX, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return Err(StorageCondition::CapacityExceeded);
        }
        words.checked_mul(8).ok_or(StorageCondition::InvalidSize)
    }

    #[cfg(feature = "test-support")]
    fn record_successful_allocation_for_test(&self) {
        let _ = self.fail_allocation_after_for_test.fetch_update(
            Ordering::Relaxed,
            Ordering::Relaxed,
            |remaining| (remaining != 0 && remaining != usize::MAX).then(|| remaining - 1),
        );
    }

    fn allocate_after_gate(
        &self,
        thread: &mut Thread,
        kind: PageKind,
        tag: TypeTag,
        words: usize,
        bytes: usize,
    ) -> Result<Word, StorageCondition> {
        let mut minor_collected = false;
        let mut full_collected = false;

        if self.collection_due(thread, bytes) {
            self.collect_for_allocation(thread, false)?;
            minor_collected = true;
        }

        loop {
            let error = if kind == PageKind::Large || bytes >= LARGE_OBJECT {
                match self.allocate_large_once(thread, words, bytes, tag) {
                    Ok(value) => return Ok(value),
                    Err(error) => error,
                }
            } else {
                // The gate prevents another allocation-triggered collection while a native
                // thread with a stable Safe snapshot consumes its TLAB.
                match self.allocate_fast(thread, kind, tag, words, true) {
                    Ok(TlabAttempt::Allocated(value)) => return Ok(value),
                    Ok(TlabAttempt::LogFull) => {
                        let log_recycled = {
                            let _state = self.lock_state();
                            if self.pending_page_error.load(Ordering::Acquire)
                                || thread.reconciled_allocation_count()
                                    != thread.pending_allocation_count()
                            {
                                false
                            } else {
                                // Keep the state lock until reset so another flush cannot mark the
                                // old published count reconciled after this log wraps to zero.
                                thread.reset_allocation_log();
                                true
                            }
                        };
                        if log_recycled {
                            continue;
                        }
                        StorageCondition::CapacityExceeded
                    }
                    Ok(TlabAttempt::NeedsRefill) => match self.refill_tlab(thread, kind) {
                        Ok(()) => continue,
                        Err(error) => error,
                    },
                    Err(error) => error,
                }
            };
            if error != StorageCondition::CapacityExceeded {
                return Err(error);
            }
            let full = if !minor_collected {
                false
            } else if !full_collected {
                true
            } else {
                return Err(error);
            };
            self.collect_for_allocation(thread, full)?;
            minor_collected |= !full;
            full_collected |= full;
        }
    }

    fn collect_for_allocation(
        &self,
        thread: &mut Thread,
        full: bool,
    ) -> Result<(), StorageCondition> {
        if self.pending_page_error.load(Ordering::Acquire)
            && self.take_pending_page_error().is_some()
        {
            return Err(StorageCondition::PageOperationFailed);
        }
        match self.collect_with_gate(thread, full) {
            Ok(()) => Ok(()),
            Err(_page_error) => {
                let _ = self.take_pending_page_error();
                Err(StorageCondition::PageOperationFailed)
            }
        }
    }

    pub(crate) fn acquire_slow_path_gate(
        &self,
        thread: &mut Thread,
        // Captured by the caller so this function's changing wait frame is excluded.
        stack_scan_start: Option<usize>,
    ) -> SlowPathGuard<'_> {
        let pointer = std::ptr::from_mut(thread).expose_provenance();
        loop {
            let mut generation = self
                .slow_path_generation
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let observed_generation = *generation;
            match self.slow_path_gate.try_lock() {
                Ok(guard) => {
                    drop(generation);
                    self.unpark_gate_waiter(thread, pointer);
                    return SlowPathGuard {
                        heap: self,
                        guard: Some(guard),
                    };
                }
                Err(TryLockError::Poisoned(error)) => {
                    self.unpark_gate_waiter(thread, pointer);
                    return SlowPathGuard {
                        heap: self,
                        guard: Some(error.into_inner()),
                    };
                }
                Err(TryLockError::WouldBlock) => {
                    // Serialize waiter publication with gate release so a waiter cannot
                    // join the parked set after the previous generation clears it.
                    self.park_gate_waiter(thread, pointer, stack_scan_start);
                    while *generation == observed_generation {
                        generation = self
                            .slow_path_ready
                            .wait(generation)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                    self.unpark_gate_waiter(thread, pointer);
                }
            }
        }
    }

    fn park_gate_waiter(
        &self,
        thread: &mut Thread,
        pointer: usize,
        stack_scan_start: Option<usize>,
    ) {
        let mut stop_world = self
            .stop_world
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stop_world.gate_parked.insert(pointer) {
            self.slow_path_gate_waiters.fetch_add(1, Ordering::Relaxed);
        }
        if thread.native_state() != crate::NativeState::Native {
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
            thread.publish_snapshot_with_stack_pointer(stack_scan_start);
            thread.state = crate::SafepointState::Parked;
            stop_world.parked.insert(pointer);
        }
        drop(stop_world);
        self.stop_world_ready.notify_all();
    }

    fn unpark_gate_waiter(&self, thread: &mut Thread, pointer: usize) {
        let mut stop_world = self
            .stop_world
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if stop_world.gate_parked.remove(&pointer) {
            self.slow_path_gate_waiters.fetch_sub(1, Ordering::Relaxed);
        }
        stop_world.parked.remove(&pointer);
        if thread.state == crate::SafepointState::Parked {
            thread.state = if thread.native_state() == crate::NativeState::Native {
                crate::SafepointState::Safe
            } else if thread.safepoint_request == 0 {
                crate::SafepointState::Running
            } else {
                crate::SafepointState::PollRequested
            };
        }
    }

    pub(crate) fn reset_allocation_debt(&self) {
        let state = self.lock_state();
        for thread in state.threads.iter().copied() {
            // SAFETY: callers hold the stop-the-world phase until every debt is reset.
            unsafe { (*thread).bytes_cons = 0 };
        }
    }
}

impl Heap {
    pub(crate) fn flush_pending_allocations(&self, state: &mut State) {
        if let Err(error) = state.flush_pending_allocations() {
            self.remember_page_error(state, error);
        }
    }
    pub(crate) fn flush_pending_allocation_for(&self, state: &mut State, address: usize) -> bool {
        match state.flush_pending_allocation_for(address) {
            Ok(found) => found,
            Err(error) => {
                self.remember_page_error(state, error);
                false
            }
        }
    }
    pub(super) fn remember_page_error(&self, state: &mut State, error: PageError) {
        if state.pending_page_error.is_none() {
            state.pending_page_error = Some(error);
        }
        self.pending_page_error.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::{Heap, Ordering, StorageCondition, Thread};
    use crate::heap::{HeapConfig, PageError};

    #[test]
    fn allocation_collection_reports_pending_page_failure_once() {
        let heap = Heap::new(HeapConfig::default());
        let mut thread = Thread::new();
        assert_eq!(heap.register_thread(&mut thread), Ok(()));
        let gate = heap.acquire_slow_path_gate(&mut thread, None);
        heap.lock_state().pending_page_error = Some(PageError::AdviceFailed);
        heap.pending_page_error.store(true, Ordering::Release);

        assert_eq!(
            heap.collect_for_allocation(&mut thread, false),
            Err(StorageCondition::PageOperationFailed)
        );
        assert_eq!(heap.take_pending_page_error(), None);
        assert_eq!(heap.collect_for_allocation(&mut thread, false), Ok(()));
        drop(gate);
        heap.unregister_thread(&thread);
    }

    #[test]
    fn reservation_overflow_is_reported_on_allocation() {
        let heap = Heap::new(HeapConfig {
            dynamic_space_size: usize::MAX,
            ..HeapConfig::default()
        });
        assert_eq!(
            heap.lock_state().page_error,
            Some(PageError::AddressSpaceOverflow)
        );
        let mut thread = Thread::new();
        assert_eq!(heap.register_thread(&mut thread), Ok(()));
        assert_eq!(
            heap.alloc_cons(&mut thread, crate::Word::NIL, crate::Word::NIL),
            Err(StorageCondition::PageOperationFailed)
        );
        heap.unregister_thread(&thread);
    }
}
