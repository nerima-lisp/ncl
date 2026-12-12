use core::ffi::{c_int, c_void};

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Map,
    Protect,
    Advise,
    #[cfg(target_os = "macos")]
    ProtectThenAdvise,
}

#[cfg(test)]
std::thread_local! {
    static NEXT_FAULT: core::cell::Cell<Option<Fault>> = const { core::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn fail_next(fault: Fault) {
    NEXT_FAULT.set(Some(fault));
}

#[cfg(test)]
fn take_fault(fault: Fault) -> bool {
    NEXT_FAULT.with(|next| {
        #[cfg(target_os = "macos")]
        if next.get() == Some(Fault::ProtectThenAdvise) && fault == Fault::Protect {
            next.set(Some(Fault::Advise));
            return true;
        }
        if next.get() == Some(fault) {
            next.set(None);
            true
        } else {
            false
        }
    })
}

pub(super) unsafe fn map(capacity: usize, flags: c_int) -> *mut c_void {
    #[cfg(test)]
    if take_fault(Fault::Map) {
        return core::ptr::without_provenance_mut(usize::MAX);
    }
    // SAFETY: the caller provides the validated reservation length and mapping flags.
    unsafe {
        crate::os::declarations::mmap(
            core::ptr::null_mut(),
            capacity,
            super::PROT_NONE,
            flags,
            -1,
            0,
        )
    }
}

pub(super) unsafe fn protect(address: *mut c_void, len: usize, protection: c_int) -> c_int {
    #[cfg(test)]
    if take_fault(Fault::Protect) {
        return -1;
    }
    // SAFETY: the caller provides a valid mapped, aligned range and protection flags.
    unsafe { crate::os::declarations::mprotect(address, len, protection) }
}

pub(super) unsafe fn advise(address: *mut c_void, len: usize, advice: c_int) -> c_int {
    #[cfg(test)]
    if take_fault(Fault::Advise) {
        return -1;
    }
    // SAFETY: the caller provides a valid mapped, aligned range and advice value.
    unsafe { crate::os::declarations::madvise(address, len, advice) }
}
