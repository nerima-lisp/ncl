#[cfg(target_os = "linux")]
use std::ptr;

// Conservative scanning compares arbitrary bits as candidates without dereferencing them.
// ASan reports poisoned stack words; TSan builds check other threads for races instead.
#[cfg(ncl_asan)]
pub(super) unsafe fn read_stack_word(pointer: *const u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    let value: u64;
    #[cfg(target_arch = "x86_64")]
    // SAFETY: the caller supplies an aligned word within a stack in this process.
    unsafe {
        core::arch::asm!(
            "mov {value}, [{pointer}]",
            value = out(reg) value,
            pointer = in(reg) pointer,
            options(nostack, readonly, preserves_flags)
        );
    }
    #[cfg(target_arch = "aarch64")]
    let value: u64;
    #[cfg(target_arch = "aarch64")]
    // SAFETY: the caller supplies an aligned word within a stack in this process.
    unsafe {
        core::arch::asm!(
            "ldr {value}, [{pointer}]",
            value = out(reg) value,
            pointer = in(reg) pointer,
            options(nostack, readonly, preserves_flags)
        );
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    // SAFETY: the caller supplies an aligned word within a stack in this process.
    let value = unsafe { pointer.read() };
    value
}

#[cfg(target_os = "macos")]
pub(super) fn current_stack_bounds() -> Option<(usize, usize)> {
    // SAFETY: pthread_self identifies the calling thread and both APIs return its live stack extent.
    unsafe {
        let thread = crate::os::declarations::pthread_self();
        let top = crate::os::declarations::pthread_get_stackaddr_np(thread).addr();
        let size = crate::os::declarations::pthread_get_stacksize_np(thread);
        top.checked_sub(size).map(|start| (start, top))
    }
}

#[cfg(target_os = "linux")]
pub(super) fn current_stack_bounds() -> Option<(usize, usize)> {
    let mut attr = [0_usize; 128 / std::mem::size_of::<usize>()];
    let mut start = ptr::null_mut();
    let mut size = 0;
    // SAFETY: pthread attributes are written to platform ABI storage and destroyed after use.
    let result = unsafe {
        let thread = crate::os::declarations::pthread_self();
        let result = crate::os::declarations::pthread_getattr_np(thread, attr.as_mut_ptr().cast());
        if result == 0 {
            let result = crate::os::declarations::pthread_attr_getstack(
                attr.as_ptr().cast(),
                &raw mut start,
                &raw mut size,
            );
            let _ = crate::os::declarations::pthread_attr_destroy(attr.as_mut_ptr().cast());
            result
        } else {
            result
        }
    };
    (result == 0).then_some((start.addr(), start.addr().saturating_add(size)))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) const fn current_stack_bounds() -> Option<(usize, usize)> {
    None
}

#[cfg(target_arch = "x86_64")]
#[expect(
    clippy::inline_always,
    reason = "Callers capture a stable stack boundary before entering a blocking wait."
)]
#[inline(always)]
pub fn current_stack_pointer() -> usize {
    let stack_pointer: usize;
    // SAFETY: this reads the current stack pointer without accessing memory or changing state.
    unsafe {
        core::arch::asm!(
            "mov {}, rsp",
            out(reg) stack_pointer,
            options(nomem, nostack, preserves_flags)
        );
    }
    stack_pointer
}

#[cfg(target_arch = "aarch64")]
#[expect(
    clippy::inline_always,
    reason = "Callers capture a stable stack boundary before entering a blocking wait."
)]
#[inline(always)]
pub fn current_stack_pointer() -> usize {
    let stack_pointer: usize;
    // SAFETY: this reads the current stack pointer without accessing memory or changing state.
    unsafe {
        core::arch::asm!(
            "mov {}, sp",
            out(reg) stack_pointer,
            options(nomem, nostack, preserves_flags)
        );
    }
    stack_pointer
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub const fn current_stack_pointer() -> Option<usize> {
    None
}

impl super::Thread {
    pub(crate) fn publish_snapshot_with_stack_pointer(&mut self, stack_pointer: Option<usize>) {
        self.publish_stack_interval_with_stack_pointer(stack_pointer);
        self.callee_saved = crate::snapshot_callee_saved();
    }

    pub(crate) fn publish_stack_interval(&mut self) {
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        let stack_pointer = Some(current_stack_pointer());
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let stack_pointer = current_stack_pointer();
        self.publish_stack_interval_with_stack_pointer(stack_pointer);
    }

    pub(crate) fn publish_stack_interval_with_stack_pointer(
        &mut self,
        stack_pointer: Option<usize>,
    ) {
        self.stack_bounds = current_stack_bounds();
        self.stack_scan_start =
            self.stack_bounds
                .zip(stack_pointer)
                .and_then(|(bounds, stack_pointer)| {
                    super::gc_state::valid_stack_interval(bounds, stack_pointer)
                        .then_some(stack_pointer)
                });
    }
}

/// Stack kept free for the handlers of an exhausted control stack.
const HANDLER_RESERVE_BYTES: usize = 256 * 1024;
/// Stack kept free below the handlers for the Rust frames that run between two
/// checks.
const MARGIN_RESERVE_BYTES: usize = 256 * 1024;

impl super::Thread {
    /// Take the control-stack floor of the calling thread, which runs this
    /// context from now on. A platform without stack bounds leaves it unchecked.
    pub(crate) fn install_stack_limit(&mut self) {
        self.set_stack_floor(current_stack_bounds().map_or(0, |(floor, _)| floor));
    }

    /// Check the control stack against `floor`, or not at all when it is zero.
    pub const fn set_stack_floor(&mut self, floor: usize) {
        self.stack_floor = floor;
        self.restore_stack_limit();
    }

    /// Keep both reserves free below the limit.
    pub const fn restore_stack_limit(&mut self) {
        self.stack_limit = self.limit_above(HANDLER_RESERVE_BYTES + MARGIN_RESERVE_BYTES);
    }

    /// Give the handler reserve to the code that handles an exhausted stack.
    pub const fn lower_stack_limit(&mut self) {
        self.stack_limit = self.limit_above(MARGIN_RESERVE_BYTES);
    }

    /// Whether the calling thread's stack has grown below `limit`.
    #[must_use]
    pub fn stack_is_below(limit: usize) -> bool {
        current_stack_pointer() < limit
    }

    /// The lowest address a frame may reach, or zero when unchecked.
    #[must_use]
    pub const fn stack_limit(&self) -> usize {
        self.stack_limit
    }

    const fn limit_above(&self, reserve: usize) -> usize {
        if self.stack_floor == 0 {
            0
        } else {
            self.stack_floor.saturating_add(reserve)
        }
    }
}
