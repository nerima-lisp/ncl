use super::{LOGICAL_PAGE_SIZE, PageError, PageRange, checked_lcm, vm};
use vm::Fault;

fn capacity() -> usize {
    // SAFETY: getpagesize has no pointer arguments.
    let host = usize::try_from(unsafe { crate::os::declarations::getpagesize() }).unwrap_or(0);
    let size = checked_lcm(LOGICAL_PAGE_SIZE, host).unwrap_or(0);
    assert!(size > 0);
    size
}

fn range() -> PageRange {
    PageRange::reserve(capacity()).unwrap_or_else(|error| panic!("reservation failed: {error:?}"))
}

#[test]
fn mapping_failure_is_reported_and_does_not_affect_later_reservations() {
    vm::fail_next(Fault::Map);
    assert!(matches!(
        PageRange::reserve(capacity()),
        Err(PageError::MappingFailed)
    ));
    assert!(PageRange::reserve(capacity()).is_ok());
}

#[test]
fn heap_mapping_failure_is_reported_by_small_and_large_allocations() {
    vm::fail_next(Fault::Map);
    let heap = crate::Heap::new(crate::HeapConfig::default());
    assert_eq!(heap.lock_state().page_error, Some(PageError::MappingFailed));
    let mut thread = crate::Thread::new();
    assert_eq!(heap.register_thread(&mut thread), Ok(()));
    assert_eq!(
        heap.alloc_cons(&mut thread, crate::Word::NIL, crate::Word::NIL),
        Err(crate::StorageCondition::PageOperationFailed)
    );
    assert_eq!(
        heap.alloc_large(&mut thread, crate::TypeTag { widetag: 1 }, 2048),
        Err(crate::StorageCondition::PageOperationFailed)
    );
    heap.unregister_thread(&thread);
}

#[test]
fn protection_failure_during_commit_preserves_the_uncommitted_state() {
    let mut range = range();
    vm::fail_next(Fault::Protect);
    assert_eq!(range.commit_page(0), Err(PageError::ProtectionFailed));
    assert_eq!(range.is_group_committed(0), Some(false));
    assert_eq!(range.commit_page(0), Ok(()));
    assert_eq!(range.is_group_committed(0), Some(true));
}

#[test]
fn advice_failure_during_decommit_preserves_the_committed_state() {
    let mut range = range();
    assert_eq!(range.commit_page(0), Ok(()));
    vm::fail_next(Fault::Advise);
    assert_eq!(range.decommit_group(0), Err(PageError::AdviceFailed));
    assert_eq!(range.is_group_committed(0), Some(true));
    assert_eq!(range.decommit_group(0), Ok(()));
    assert_eq!(range.is_group_committed(0), Some(false));
}

#[test]
fn protection_failure_during_decommit_preserves_the_committed_state() {
    let mut range = range();
    assert_eq!(range.commit_page(0), Ok(()));
    vm::fail_next(Fault::Protect);
    assert_eq!(range.decommit_group(0), Err(PageError::ProtectionFailed));
    assert_eq!(range.is_group_committed(0), Some(true));
    assert_eq!(range.decommit_group(0), Ok(()));
}

#[test]
fn taking_a_page_zeroes_it_with_and_without_backing() {
    let mut range = range();
    let pointer = range
        .page_pointer(0)
        .unwrap_or_else(|| panic!("page is missing"));
    for has_backing in [false, true] {
        assert_eq!(range.is_group_committed(0), Some(has_backing));
        assert_eq!(range.take_page(0), Ok(()));
        // SAFETY: take_page committed the whole logical page.
        let bytes = unsafe { core::slice::from_raw_parts_mut(pointer.as_ptr(), LOGICAL_PAGE_SIZE) };
        assert!(bytes.iter().all(|byte| *byte == 0));
        bytes.fill(0xa5);
    }
    assert_eq!(range.decommit_group(0), Ok(()));
    assert_eq!(range.take_page(0), Ok(()));
    // SAFETY: take_page committed the whole logical page.
    let bytes = unsafe { core::slice::from_raw_parts(pointer.as_ptr(), LOGICAL_PAGE_SIZE) };
    assert!(bytes.iter().all(|byte| *byte == 0));
    assert_eq!(
        range.take_page(range.page_count()),
        Err(PageError::PageOutOfBounds)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn advice_failure_during_recommit_keeps_the_group_reusable() {
    let mut range = range();
    assert_eq!(range.commit_page(0), Ok(()));
    assert_eq!(range.decommit_group(0), Ok(()));
    vm::fail_next(Fault::Advise);
    assert_eq!(range.commit_page(0), Err(PageError::AdviceFailed));
    assert_eq!(range.is_group_committed(0), Some(false));
    assert_eq!(range.commit_page(0), Ok(()));
}

#[cfg(target_os = "macos")]
#[test]
fn failed_decommit_and_rollback_can_be_reclaimed() {
    let mut range = range();
    assert_eq!(range.commit_page(0), Ok(()));
    let pointer = range
        .page_pointer(0)
        .unwrap_or_else(|| panic!("page is missing"));
    // SAFETY: the page has just been committed and remains mapped.
    unsafe { pointer.as_ptr().write(7) };
    vm::fail_next(Fault::ProtectThenAdvise);
    assert_eq!(range.decommit_group(0), Err(PageError::ProtectionFailed));
    assert_eq!(range.is_group_committed(0), Some(true));
    assert_eq!(range.commit_page(0), Ok(()));
    // SAFETY: the failed decommit left the group committed and commit_page reclaimed it.
    assert_eq!(unsafe { pointer.as_ptr().read() }, 0);
}

#[cfg(target_os = "macos")]
#[test]
fn taking_a_page_reclaims_a_group_left_reusable_by_a_failed_decommit() {
    let mut range = range();
    assert_eq!(range.take_page(0), Ok(()));
    vm::fail_next(Fault::ProtectThenAdvise);
    assert_eq!(range.decommit_group(0), Err(PageError::ProtectionFailed));
    vm::fail_next(Fault::Advise);
    assert_eq!(range.take_page(0), Err(PageError::AdviceFailed));
    assert_eq!(range.take_page(0), Ok(()));
}
