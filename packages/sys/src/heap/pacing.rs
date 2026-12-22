//! Decide when an allocation has to collect.
//!
//! A collection copies the survivors of the last two intervals into free space,
//! so it has to start while that space still holds them. The per-thread debt
//! does not bound this: the heap is shared, and a mostly live heap has little
//! room. Each collection therefore budgets the volume all threads may allocate
//! before the next one.

use crate::Thread;
use crate::heap::HeapConfig;
use crate::heap_state::Object;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Allocation volume between collections while free space is plentiful.
const DEFAULT_COLLECTION_INTERVAL: usize = 16 * 1024 * 1024;
/// The smallest heap-wide budget, so a full heap does not collect on every page.
const MINIMUM_BUDGET: usize = 4 * 1024 * 1024;

impl Default for HeapConfig {
    fn default() -> Self {
        Self {
            dynamic_space_size: 64 * 1024 * 1024,
            bytes_considered_between_gcs: DEFAULT_COLLECTION_INTERVAL,
        }
    }
}

#[derive(Debug)]
pub(super) struct Pacing {
    available_after_collection: AtomicUsize,
    budget: AtomicUsize,
}

/// The next collection moves at most the young survivors and what is allocated
/// until then. The latter appears twice in `young + budget <= free - budget`.
fn budget_for(available: usize, young: usize) -> usize {
    (available.saturating_sub(young.saturating_add(MINIMUM_BUDGET)) / 2).max(MINIMUM_BUDGET)
}

impl Pacing {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            available_after_collection: AtomicUsize::new(capacity),
            budget: AtomicUsize::new(budget_for(capacity, 0)),
        }
    }

    pub(super) fn record(&self, available: usize, objects: &[Object]) {
        let young = objects
            .iter()
            .filter(|object| object.alive && !object.pinned && object.generation < 2)
            .map(|object| object.words.len() * 8)
            .sum();
        self.available_after_collection
            .store(available, Ordering::Release);
        self.budget
            .store(budget_for(available, young), Ordering::Release);
    }
}

impl super::Heap {
    /// Whether this thread must collect before allocating `bytes`.
    ///
    /// Intervals above the default ask to collect less often than the budget
    /// allows and are left as configured.
    pub(super) fn collection_due(&self, thread: &Thread, bytes: usize) -> bool {
        let interval = self.config.bytes_considered_between_gcs;
        let over_debt = thread
            .bytes_cons
            .checked_add(bytes)
            .is_none_or(|debt| debt > interval);
        over_debt
            || (interval <= DEFAULT_COLLECTION_INTERVAL
                && self
                    .pacing
                    .available_after_collection
                    .load(Ordering::Acquire)
                    .saturating_sub(self.available_bytes.load(Ordering::Acquire))
                    > self.pacing.budget.load(Ordering::Acquire))
    }
}
