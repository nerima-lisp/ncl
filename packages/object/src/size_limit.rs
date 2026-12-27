//! Bounds on requests whose size a Lisp program chose.

use crate::{ObjectError, Runtime, StorageCondition};

/// The bytes one request may still take from the configured dynamic space.
///
/// Rust aborts the process when an allocation fails, so a caller-chosen count
/// passes [`Self::admit`] before anything is sized from it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SizeLimit {
    bytes: usize,
}

/// An element count whose size passed [`SizeLimit::admit`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmittedCount(usize);

impl SizeLimit {
    /// The limit of the dynamic space `runtime` was configured with.
    #[must_use]
    pub fn of(runtime: &Runtime) -> Self {
        Self {
            bytes: runtime.gc_config().dynamic_space_size,
        }
    }

    /// The limit that is left once the request holds `bytes`.
    #[must_use]
    pub const fn less(self, bytes: usize) -> Self {
        Self {
            bytes: self.bytes.saturating_sub(bytes),
        }
    }

    /// Admit `count` elements of `bytes_each` bytes.
    ///
    /// # Errors
    ///
    /// Returns [`StorageCondition::CapacityExceeded`] when the elements need
    /// more bytes than the limit, including a size that `usize` cannot hold.
    pub fn admit(self, count: usize, bytes_each: usize) -> Result<AdmittedCount, ObjectError> {
        count
            .checked_mul(bytes_each)
            .filter(|bytes| *bytes <= self.bytes)
            .map(|_| AdmittedCount(count))
            .ok_or(ObjectError::Storage(StorageCondition::CapacityExceeded))
    }
}

impl AdmittedCount {
    /// The admitted count.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}
