//! Bounded numeric domains used by the HIR type lattice.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{Display, Formatter};

#[path = "numeric/range_bounds.rs"]
mod range_bounds;
use self::range_bounds::NumericRangeBounds;

/// A numeric representation whose range can be bounded in HIR.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NumericDomain {
    /// Integers represented by signed 64-bit boundaries.
    Integer,
    /// Single-precision floating-point values.
    SingleFloat,
    /// Double-precision floating-point values.
    DoubleFloat,
}

/// A numeric value used as a range endpoint or member.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NumericValue {
    /// An integer value.
    Integer(i64),
    /// A single-precision float's IEEE 754 bit pattern.
    SingleFloat(u32),
    /// A double-precision float's IEEE 754 bit pattern.
    DoubleFloat(u64),
}

impl NumericValue {
    /// Returns the representation used by this value.
    #[must_use]
    pub const fn domain(self) -> NumericDomain {
        match self {
            Self::Integer(_) => NumericDomain::Integer,
            Self::SingleFloat(_) => NumericDomain::SingleFloat,
            Self::DoubleFloat(_) => NumericDomain::DoubleFloat,
        }
    }

    const fn is_nan(self) -> bool {
        match self {
            Self::Integer(_) => false,
            Self::SingleFloat(bits) => f32::from_bits(bits).is_nan(),
            Self::DoubleFloat(bits) => f64::from_bits(bits).is_nan(),
        }
    }

    fn cmp(self, other: Self) -> Ordering {
        self.order_key().cmp(&other.order_key())
    }

    fn partial_cmp(self, other: Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Integer(left), Self::Integer(right)) => Some(left.cmp(&right)),
            (Self::SingleFloat(left), Self::SingleFloat(right)) => {
                f32::from_bits(left).partial_cmp(&f32::from_bits(right))
            }
            (Self::DoubleFloat(left), Self::DoubleFloat(right)) => {
                f64::from_bits(left).partial_cmp(&f64::from_bits(right))
            }
            (Self::Integer(_), Self::SingleFloat(_) | Self::DoubleFloat(_))
            | (Self::SingleFloat(_), Self::Integer(_) | Self::DoubleFloat(_))
            | (Self::DoubleFloat(_), Self::Integer(_) | Self::SingleFloat(_)) => None,
        }
    }

    fn order_key(self) -> (u8, i128) {
        match self {
            Self::Integer(value) => (0, i128::from(value)),
            Self::SingleFloat(bits) => (1, i128::from(single_float_order_key(bits))),
            Self::DoubleFloat(bits) => (2, i128::from(double_float_order_key(bits))),
        }
    }
}

/// An inclusive or exclusive endpoint in a numeric range.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NumericBound {
    value: NumericValue,
    inclusive: bool,
}

impl NumericBound {
    /// Creates an inclusive endpoint.
    #[must_use]
    pub const fn inclusive(value: NumericValue) -> Self {
        Self {
            value,
            inclusive: true,
        }
    }

    /// Creates an exclusive endpoint.
    #[must_use]
    pub const fn exclusive(value: NumericValue) -> Self {
        Self {
            value,
            inclusive: false,
        }
    }

    /// Returns this endpoint's numeric value.
    #[must_use]
    pub const fn value(self) -> NumericValue {
        self.value
    }

    /// Returns whether this endpoint includes its value.
    #[must_use]
    pub const fn is_inclusive(self) -> bool {
        self.inclusive
    }

    const fn canonicalized(self) -> Self {
        let value = match self.value {
            NumericValue::SingleFloat(bits) if bits.trailing_zeros() >= 31 => {
                NumericValue::SingleFloat(0)
            }
            NumericValue::DoubleFloat(bits) if bits.trailing_zeros() >= 63 => {
                NumericValue::DoubleFloat(0)
            }
            _ => self.value, // check-added-lines: allow(wildcard) integers and nonzero floats remain unchanged
        };
        Self {
            value,
            inclusive: self.inclusive,
        }
    }
}

/// An interval over one numeric representation.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct NumericRange {
    domain: NumericDomain,
    lower: Option<NumericBound>,
    upper: Option<NumericBound>,
    bounds: NumericRangeBounds,
}

impl NumericRange {
    /// Creates a range after checking endpoint domains and interval order.
    ///
    /// # Errors
    ///
    /// Returns `NumericRangeError` when an endpoint has the wrong representation,
    /// is NaN, or makes the interval empty.
    pub fn new(
        domain: NumericDomain,
        lower: Option<NumericBound>,
        upper: Option<NumericBound>,
    ) -> Result<Self, NumericRangeError> {
        let lower = lower.map(NumericBound::canonicalized);
        let upper = upper.map(NumericBound::canonicalized);
        let bounds = NumericRangeBounds::new(domain, lower, upper)?;
        if let (Some(lower), Some(upper)) = (lower, upper) {
            match lower.value.cmp(upper.value) {
                Ordering::Greater => return Err(NumericRangeError::EmptyInterval),
                Ordering::Equal => {
                    if !(lower.inclusive && upper.inclusive) {
                        return Err(NumericRangeError::EmptyInterval);
                    }
                }
                Ordering::Less => {}
            }
        }
        if bounds.is_empty() {
            return Err(NumericRangeError::EmptyInterval);
        }
        Ok(Self {
            domain,
            lower,
            upper,
            bounds,
        })
    }

    /// Returns the numeric representation covered by this range.
    #[must_use]
    pub const fn domain(self) -> NumericDomain {
        self.domain
    }

    /// Returns the lower endpoint, or `None` when unbounded below.
    #[must_use]
    pub const fn lower(self) -> Option<NumericBound> {
        self.lower
    }

    /// Returns the upper endpoint, or `None` when unbounded above.
    #[must_use]
    pub const fn upper(self) -> Option<NumericBound> {
        self.upper
    }

    pub(super) fn contains_range(self, other: Self) -> bool {
        self.bounds.contains_range(other.bounds)
    }

    pub(super) fn is_disjoint(self, other: Self) -> bool {
        self.bounds.is_disjoint(other.bounds)
    }

    pub(super) fn contains_value(self, value: NumericValue) -> Option<bool> {
        if self.domain != value.domain() {
            return None;
        }
        let above_lower = self
            .lower
            .is_none_or(|bound| match value.partial_cmp(bound.value) {
                Some(Ordering::Greater) => true,
                Some(Ordering::Equal) => bound.inclusive,
                Some(Ordering::Less) | None => false,
            });
        let below_upper = self
            .upper
            .is_none_or(|bound| match value.partial_cmp(bound.value) {
                Some(Ordering::Less) => true,
                Some(Ordering::Equal) => bound.inclusive,
                Some(Ordering::Greater) | None => false,
            });
        Some(above_lower && below_upper)
    }

    pub(super) const fn singleton(self) -> Option<NumericValue> {
        self.bounds.singleton()
    }

    pub(super) fn covers_single_float_domain(self) -> bool {
        self.bounds.covers_single_float_domain()
    }

    pub(super) fn covers_double_float_domain(self) -> bool {
        self.bounds.covers_double_float_domain()
    }
}

impl std::fmt::Debug for NumericRange {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NumericRange")
            .field("domain", &self.domain)
            .field("lower", &self.lower)
            .field("upper", &self.upper)
            .finish_non_exhaustive()
    }
}

const fn single_float_order_key(bits: u32) -> u32 {
    if bits & 0x8000_0000 != 0 {
        !bits
    } else if bits == 0 {
        0x7fff_ffff
    } else {
        0x8000_0000 | (bits - 1)
    }
}

const fn double_float_order_key(bits: u64) -> u64 {
    if bits & 0x8000_0000_0000_0000 != 0 {
        !bits
    } else if bits == 0 {
        0x7fff_ffff_ffff_ffff
    } else {
        0x8000_0000_0000_0000 | (bits - 1)
    }
}

const fn single_float_from_order_key(key: u32) -> u32 {
    if key <= 0x7fff_ffff {
        !key
    } else {
        (key & 0x7fff_ffff) + 1
    }
}

const fn double_float_from_order_key(key: u64) -> u64 {
    if key <= 0x7fff_ffff_ffff_ffff {
        !key
    } else {
        (key & 0x7fff_ffff_ffff_ffff) + 1
    }
}

fn lower_bound_contains<T: Copy + Ord>(container: Option<T>, candidate: Option<T>) -> bool {
    match (container, candidate) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(container), Some(candidate)) => candidate >= container,
    }
}

fn upper_bound_contains<T: Copy + Ord>(container: Option<T>, candidate: Option<T>) -> bool {
    match (container, candidate) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(container), Some(candidate)) => candidate <= container,
    }
}

fn ends_before<T: Ord>(upper: Option<T>, lower: Option<T>) -> bool {
    match (upper, lower) {
        (Some(upper), Some(lower)) => upper < lower,
        _ => false, // check-added-lines: allow(wildcard) unbounded endpoints cannot prove order
    }
}

/// Errors from constructing an invalid numeric interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NumericRangeError {
    /// A boundary uses a different representation from the range.
    DomainMismatch {
        /// The representation required by the range.
        expected: NumericDomain,
        /// The representation supplied by the boundary.
        actual: NumericDomain,
    },
    /// NaN cannot define an ordered interval boundary.
    NaNBoundary,
    /// The endpoints describe no numeric values.
    EmptyInterval,
}

impl Display for NumericRangeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "numeric range error: {self:?}")
    }
}

impl Error for NumericRangeError {}
