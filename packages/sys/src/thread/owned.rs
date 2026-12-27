use super::Thread;
use core::ops::{Deref, DerefMut};
use core::ptr::NonNull;

/// Owns a thread at a stable address.
pub struct OwnedThread(NonNull<Thread>);

impl OwnedThread {
    /// Allocate a thread at a stable address.
    #[must_use]
    pub fn new(thread: Thread) -> Self {
        Self(NonNull::from(Box::leak(Box::new(thread))))
    }

    /// Return the allocation's original pointer.
    #[must_use]
    pub const fn pointer(&self) -> NonNull<Thread> {
        self.0
    }

    /// Borrow the owned thread.
    #[must_use]
    pub const fn get(&self) -> &Thread {
        // SAFETY: the allocation remains live until drop and is borrowed through self.
        unsafe { self.0.as_ref() }
    }

    /// Exclusively borrow the owned thread.
    pub const fn get_mut(&mut self) -> &mut Thread {
        // SAFETY: the allocation remains live until drop and self is exclusively borrowed.
        unsafe { self.0.as_mut() }
    }
}

impl Deref for OwnedThread {
    type Target = Thread;

    fn deref(&self) -> &Thread {
        self.get()
    }
}

impl core::fmt::Debug for OwnedThread {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.get().fmt(formatter)
    }
}

impl DerefMut for OwnedThread {
    fn deref_mut(&mut self) -> &mut Thread {
        self.get_mut()
    }
}

impl Drop for OwnedThread {
    fn drop(&mut self) {
        // SAFETY: new leaks exactly one Box and this owner is not cloneable.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) }
    }
}
