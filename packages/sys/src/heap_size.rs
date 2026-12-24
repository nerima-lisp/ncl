//! The heap size given on the command line.

use crate::heap::LOGICAL_PAGE_SIZE;
use crate::os::declarations;

/// A dynamic-space size in bytes that the heap can reserve in whole pages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DynamicSpaceSize(usize);

/// Why a dynamic-space size was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DynamicSpaceSizeError {
    /// The text is not decimal digits followed by an optional unit.
    Malformed,
    /// The size is zero.
    Zero,
    /// The size exceeds the largest range a process can address.
    Overflow,
    /// The size is not a multiple of the GC page and the host page.
    Misaligned,
}

impl std::fmt::Display for DynamicSpaceSizeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "expected a byte count with an optional KiB, MiB, or GiB suffix",
            Self::Zero => "the size must be positive",
            Self::Overflow => "the size is too large to address",
            Self::Misaligned => "the size must be a multiple of 32KiB and of the host page size",
        })
    }
}

impl std::error::Error for DynamicSpaceSizeError {}

impl DynamicSpaceSize {
    /// The size used when none is given.
    pub const DEFAULT: Self = Self(64 * 1024 * 1024);

    /// Return the size in bytes.
    #[must_use]
    pub const fn bytes(self) -> usize {
        self.0
    }

    fn parse(text: &str, host_page_size: usize) -> Result<Self, DynamicSpaceSizeError> {
        let digits_end = text
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(text.len());
        let (digits, suffix) = text.split_at(digits_end);
        let unit = [
            ("", 1),
            ("KiB", 1 << 10),
            ("MiB", 1 << 20),
            ("GiB", 1 << 30),
        ]
        .into_iter()
        .find_map(|(name, unit)| (name == suffix).then_some(unit))
        .filter(|_| !digits.is_empty())
        .ok_or(DynamicSpaceSizeError::Malformed)?;
        let bytes = digits
            .parse::<usize>()
            .ok()
            .and_then(|count| count.checked_mul(unit))
            .filter(|bytes| isize::try_from(*bytes).is_ok())
            .ok_or(DynamicSpaceSizeError::Overflow)?;
        if bytes == 0 {
            return Err(DynamicSpaceSizeError::Zero);
        }
        if !bytes.is_multiple_of(LOGICAL_PAGE_SIZE) || !bytes.is_multiple_of(host_page_size) {
            return Err(DynamicSpaceSizeError::Misaligned);
        }
        Ok(Self(bytes))
    }
}

impl Default for DynamicSpaceSize {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl std::str::FromStr for DynamicSpaceSize {
    type Err = DynamicSpaceSizeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // SAFETY: getpagesize has no pointer arguments or thread-state preconditions.
        let host_page_size = unsafe { declarations::getpagesize() };
        let host_page_size =
            usize::try_from(host_page_size).map_err(|_| DynamicSpaceSizeError::Misaligned)?;
        Self::parse(text, host_page_size)
    }
}

#[cfg(test)]
mod tests {
    use super::{DynamicSpaceSize, DynamicSpaceSizeError};
    use crate::{Heap, HeapConfig, StorageCondition, Thread, TypeTag};

    fn parse(text: &str) -> Result<usize, DynamicSpaceSizeError> {
        DynamicSpaceSize::parse(text, 16 * 1024).map(DynamicSpaceSize::bytes)
    }

    #[test]
    fn a_size_is_a_byte_count_with_an_optional_binary_unit() {
        assert_eq!(parse("32768"), Ok(32 * 1024));
        assert_eq!(parse("32KiB"), Ok(32 * 1024));
        assert_eq!(parse("0064MiB"), Ok(64 * 1024 * 1024));
        assert_eq!(parse("8GiB"), Ok(8 * 1024 * 1024 * 1024));
    }

    #[test]
    fn malformed_sizes_are_rejected() {
        for text in [
            "",
            "MiB",
            "+64MiB",
            "-64MiB",
            " 64MiB",
            "64MiB ",
            "64 MiB",
            "64mib",
            "64MB",
            "64M",
            "0x40",
            "1.5GiB",
            "64MiBMiB",
            "６４MiB",
        ] {
            assert_eq!(
                parse(text),
                Err(DynamicSpaceSizeError::Malformed),
                "{text:?}"
            );
        }
    }

    #[test]
    fn zero_and_unaddressable_sizes_are_rejected() {
        assert_eq!(parse("0"), Err(DynamicSpaceSizeError::Zero));
        assert_eq!(parse("0GiB"), Err(DynamicSpaceSizeError::Zero));
        for text in [
            "99999999999999999999999",
            "18446744073709551615GiB",
            "8589934592GiB",
        ] {
            assert_eq!(parse(text), Err(DynamicSpaceSizeError::Overflow), "{text}");
        }
        assert_eq!(parse("8589934591GiB"), Ok(8_589_934_591 << 30));
    }

    #[test]
    fn a_size_covers_whole_gc_pages_and_whole_host_pages() {
        for text in ["1", "16KiB", "33KiB", "67108865"] {
            assert_eq!(
                parse(text),
                Err(DynamicSpaceSizeError::Misaligned),
                "{text}"
            );
        }
        let host_page_size = 64 * 1024;
        assert_eq!(
            DynamicSpaceSize::parse("96KiB", host_page_size),
            Err(DynamicSpaceSizeError::Misaligned)
        );
        assert_eq!(
            DynamicSpaceSize::parse("128KiB", host_page_size).map(DynamicSpaceSize::bytes),
            Ok(128 * 1024)
        );
    }

    #[test]
    fn the_host_accepts_the_default_size() {
        assert_eq!(
            "64MiB".parse::<DynamicSpaceSize>(),
            Ok(DynamicSpaceSize::default())
        );
        assert_eq!(
            HeapConfig::default().dynamic_space_size,
            DynamicSpaceSize::default().bytes()
        );
    }

    #[test]
    fn a_larger_heap_holds_an_object_that_the_default_heap_cannot() -> Result<(), StorageCondition>
    {
        let larger = parse("256MiB").map_err(|_| StorageCondition::InvalidSize)?;
        let words = DynamicSpaceSize::DEFAULT.bytes() / size_of::<u64>();
        for (dynamic_space_size, expected) in [
            (
                DynamicSpaceSize::DEFAULT.bytes(),
                Err(StorageCondition::CapacityExceeded),
            ),
            (larger, Ok(())),
        ] {
            let heap = Heap::new(HeapConfig {
                dynamic_space_size,
                ..HeapConfig::default()
            });
            let mut thread = Thread::new();
            heap.register_thread(&mut thread)?;
            assert_eq!(
                heap.alloc(&mut thread, TypeTag { widetag: 8 }, words)
                    .map(|_| ()),
                expected
            );
        }
        Ok(())
    }
}
