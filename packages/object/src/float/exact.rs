//! Exact ordering of real numbers.

use core::cmp::Ordering;
use core::iter::once;

use super::{compare, low_limb, rational_parts, shifted, trimmed};
use crate::{
    DoubleFloat, ObjectError, ObjectRef, ThreadContext, Word, classify_object, double_value,
};

/// A real number held exactly, so that integers and ratios of any size and
/// doubles can be ordered without rounding.
#[derive(Clone, Debug)]
pub struct ExactReal(Repr);

#[derive(Clone, Debug)]
enum Repr {
    NegativeInfinity,
    /// Magnitudes are little-endian with no high zero limb; zero is positive.
    Finite {
        negative: bool,
        numerator: Vec<u32>,
        denominator: Vec<u32>,
    },
    PositiveInfinity,
}

impl ExactReal {
    /// The value of a fixnum, bignum, ratio, or double-float, or `None` for a
    /// NaN, which has no place in the order.
    ///
    /// # Errors
    /// Returns a type error for every other object.
    pub fn from_word(ctx: &ThreadContext, word: Word) -> Result<Option<Self>, ObjectError> {
        if matches!(classify_object(ctx, word), ObjectRef::DoubleFloat(_)) {
            let value = double_value(ctx, DoubleFloat::from_word(word))?;
            return Ok(Self::from_f64(value));
        }
        let (negative, numerator, denominator) = rational_parts(ctx, word)?;
        Ok(Some(Self::finite(negative, numerator, denominator)))
    }

    /// The value of a double, or `None` for a NaN.
    #[must_use]
    pub fn from_f64(value: f64) -> Option<Self> {
        if value.is_nan() {
            return None;
        }
        if value.is_infinite() {
            return Some(Self(if value.is_sign_negative() {
                Repr::NegativeInfinity
            } else {
                Repr::PositiveInfinity
            }));
        }
        let bits = value.to_bits();
        let fraction = bits & ((1 << 52) - 1);
        let biased = (bits >> 52) & 0x7FF;
        let significand = if biased == 0 {
            fraction
        } else {
            fraction | (1 << 52)
        };
        // `value` is `significand * 2^(exponent - 1075)`.
        let exponent = biased.max(1);
        let numerator = shifted(&limbs(significand), exponent.saturating_sub(1075));
        let denominator = shifted(&[1], 1075_u64.saturating_sub(exponent));
        Some(Self::finite(
            value.is_sign_negative(),
            numerator,
            denominator,
        ))
    }

    /// The quotient of two integers, or `None` for a zero denominator.
    #[must_use]
    pub fn from_fraction(numerator: i64, denominator: i64) -> Option<Self> {
        (denominator != 0).then(|| {
            Self::finite(
                (numerator < 0) != (denominator < 0),
                limbs(numerator.unsigned_abs()),
                limbs(denominator.unsigned_abs()),
            )
        })
    }

    /// Order two reals by value.
    #[must_use]
    pub fn compare(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (
                Repr::Finite {
                    negative,
                    numerator,
                    denominator,
                },
                Repr::Finite {
                    negative: other_negative,
                    numerator: other_numerator,
                    denominator: other_denominator,
                },
            ) => {
                if negative != other_negative {
                    return other_negative.cmp(negative);
                }
                let order = compare(
                    &product(numerator, other_denominator),
                    &product(other_numerator, denominator),
                );
                if *negative { order.reverse() } else { order }
            }
            _ => self.rank().cmp(&other.rank()), // check-added-lines: allow(wildcard) at least one side is infinite
        }
    }

    const fn rank(&self) -> u8 {
        match self.0 {
            Repr::NegativeInfinity => 0,
            Repr::Finite { .. } => 1,
            Repr::PositiveInfinity => 2,
        }
    }

    fn finite(negative: bool, numerator: Vec<u32>, denominator: Vec<u32>) -> Self {
        let numerator = trimmed(numerator);
        Self(Repr::Finite {
            negative: negative && !numerator.is_empty(),
            numerator,
            denominator: trimmed(denominator),
        })
    }
}

fn limbs(value: u64) -> Vec<u32> {
    trimmed(vec![low_limb(value), low_limb(value >> 32)])
}

fn product(left: &[u32], right: &[u32]) -> Vec<u32> {
    let mut result = vec![0_u32; left.len() + right.len()];
    for (offset, &factor) in left.iter().enumerate() {
        let mut carry = 0_u64;
        // The extra zero limb receives the last carry of this row.
        for (slot, limb) in result
            .iter_mut()
            .skip(offset)
            .zip(right.iter().copied().chain(once(0)))
        {
            let wide = u64::from(*slot) + u64::from(factor) * u64::from(limb) + carry;
            *slot = low_limb(wide);
            carry = wide >> 32;
        }
    }
    trimmed(result)
}
