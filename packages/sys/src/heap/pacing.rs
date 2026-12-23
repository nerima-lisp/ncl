//! Decide when an allocation has to collect.
//!
//! A collection copies the survivors of the last two intervals into free space,
//! so it has to start while that space still holds them. The per-thread debt
//! does not bound this: the heap is shared, and a mostly live heap has little
//! room. Each collection therefore budgets the volume all threads may allocate
//! before the next one.
//!
//! Room is measured in free pages, not free bytes: a large object takes whole
//! pages, so its unused tail counts against the budget too.

use crate::Thread;
use crate::heap::HeapConfig;
use crate::heap::pages::LOGICAL_PAGE_SIZE;
use crate::heap_state::{Object, PageMetadata};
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
    /// Page bytes taken since the last collection beyond the bytes requested.
    page_tails: AtomicUsize,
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
            page_tails: AtomicUsize::new(0),
        }
    }

    /// Count the unused tail of the pages a large object took.
    pub(super) fn charge_page_tail(&self, bytes: usize) {
        let taken = bytes.next_multiple_of(LOGICAL_PAGE_SIZE);
        self.page_tails.fetch_add(taken - bytes, Ordering::AcqRel);
        super::probe::LARGE_PAGES.fetch_add(taken / LOGICAL_PAGE_SIZE, Ordering::Relaxed);
    }

    pub(super) fn record(&self, available: usize, pages: &[PageMetadata], objects: &[Object]) {
        let free_page_bytes = pages
            .iter()
            .filter(|page| page.is_free())
            .count()
            .saturating_mul(LOGICAL_PAGE_SIZE);
        let young = objects
            .iter()
            .filter(|object| object.alive && !object.pinned && object.generation < 2)
            .map(|object| object.words.len() * 8)
            .sum();
        self.available_after_collection
            .store(available, Ordering::Release);
        self.budget.store(
            budget_for(
                if super::probe::pacing() == "bytes" {
                    available
                } else {
                    available.min(free_page_bytes)
                },
                young,
            ),
            Ordering::Release,
        );
        self.page_tails.store(0, Ordering::Release);
    }
}

impl super::Heap {
    /// Whether this thread must collect before allocating `bytes`.
    ///
    /// Intervals above the default ask to collect less often than the budget
    /// allows and are left as configured.
    pub(super) fn collection_due(&self, thread: &Thread, bytes: usize) -> bool {
        let mode = super::probe::pacing();
        let interval = if mode == "main" {
            4 * 1024 * 1024
        } else {
            self.config.bytes_considered_between_gcs
        };
        let over_debt = thread
            .bytes_cons
            .checked_add(bytes)
            .is_none_or(|debt| debt > interval);
        over_debt
            || (mode != "main"
                && mode != "fixed16"
                && interval <= DEFAULT_COLLECTION_INTERVAL
                && self
                    .pacing
                    .available_after_collection
                    .load(Ordering::Acquire)
                    .saturating_sub(self.available_bytes.load(Ordering::Acquire))
                    .saturating_add(if mode == "bytes" {
                        0
                    } else {
                        self.pacing.page_tails.load(Ordering::Acquire)
                    })
                    > self.pacing.budget.load(Ordering::Acquire))
    }
}

#[cfg(test)]
mod tests {
    use super::{LOGICAL_PAGE_SIZE, Ordering, Pacing, PageMetadata};
    use crate::{Heap, HeapConfig, StorageCondition, Thread, TypeTag};

    const MEBIBYTE: usize = 1024 * 1024;

    fn pages(free: usize, taken: usize) -> Vec<PageMetadata> {
        let mut pages: Vec<_> = (0..free + taken).map(|_| PageMetadata::default()).collect();
        for page in pages.iter_mut().skip(free) {
            page.pinned = true;
        }
        pages
    }

    #[test]
    fn the_budget_comes_from_the_scarcer_of_free_bytes_and_free_pages() {
        let pacing = Pacing::new(64 * MEBIBYTE);
        let free = 16 * MEBIBYTE / LOGICAL_PAGE_SIZE;
        pacing.record(40 * MEBIBYTE, &pages(free, free), &[]);
        assert_eq!(pacing.budget.load(Ordering::Acquire), 6 * MEBIBYTE);
        pacing.record(12 * MEBIBYTE, &pages(free, free), &[]);
        assert_eq!(pacing.budget.load(Ordering::Acquire), 4 * MEBIBYTE);
    }

    #[test]
    fn a_large_object_is_charged_for_the_rest_of_its_pages() -> Result<(), StorageCondition> {
        let heap = Heap::new(HeapConfig::default());
        let mut thread = Thread::new();
        heap.register_thread(&mut thread)?;
        crate::alloc(&mut thread, &heap, TypeTag { widetag: 0x55 }, 1024)?;
        let tails = heap.pacing.page_tails.load(Ordering::Acquire);
        assert_eq!(tails + thread.bytes_cons, LOGICAL_PAGE_SIZE);
        crate::unregister_thread(&thread);
        Ok(())
    }

    #[test]
    fn page_tails_make_a_collection_due_until_the_next_record() {
        let heap = Heap::new(HeapConfig::default());
        let thread = Thread::new();
        let budget = heap.pacing.budget.load(Ordering::Acquire);
        let tail = LOGICAL_PAGE_SIZE - 8 * 1024;
        for _ in 0..=budget / tail {
            heap.pacing.charge_page_tail(8 * 1024);
        }
        assert!(heap.collection_due(&thread, 0));
        let free = 64 * MEBIBYTE / LOGICAL_PAGE_SIZE;
        heap.pacing.record(64 * MEBIBYTE, &pages(free, 0), &[]);
        assert!(!heap.collection_due(&thread, 0));
    }
}
