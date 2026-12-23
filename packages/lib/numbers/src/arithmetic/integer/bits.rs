//! Two's complement bit operations on signed integers of any size.

use core::ops::{BitAnd, BitOr, BitXor, Not};

use super::Integer;

macro_rules! bit_operator {
    ($trait:ident, $method:ident, $operator:tt) => {
        impl $trait for Integer {
            type Output = Self;

            fn $method(self, other: Self) -> Self {
                match (self, other) {
                    (Self::Small(left), Self::Small(right)) => Self::Small(left $operator right),
                    (left, right) => combine(left, right, |left, right| left $operator right),
                }
            }
        }
    };
}

bit_operator!(BitAnd, bitand, &);
bit_operator!(BitOr, bitor, |);
bit_operator!(BitXor, bitxor, ^);

impl Not for Integer {
    type Output = Self;

    fn not(self) -> Self {
        if let Self::Small(value) = self {
            return Self::Small(!value);
        }
        combine(self, Self::ZERO, |digit, _| !digit)
    }
}

impl Integer {
    /// Count the bits that differ from the sign bit.
    pub(crate) fn bit_count(self) -> i64 {
        match self.without_sign() {
            Self::Small(value) => i64::from(value.count_ones()),
            Self::Big(value) => value
                .limbs
                .iter()
                .map(|limb| i64::from(limb.count_ones()))
                .sum(),
        }
    }

    /// Return the width in bits of the two's complement form without its sign bit.
    pub(crate) fn bit_length(self) -> i64 {
        match self.without_sign() {
            Self::Small(value) => 128 - i64::from(value.leading_zeros()),
            Self::Big(value) => (0_i64..)
                .step_by(32)
                .zip(&value.limbs)
                .last()
                .map_or(0, |(below, limb)| {
                    below + 32 - i64::from(limb.leading_zeros())
                }),
        }
    }

    /// Complement a negative value, so that the bits that differ from the sign are ones.
    fn without_sign(self) -> Self {
        if self.is_negative() { !self } else { self }
    }
}

/// Apply `operator` to each pair of two's complement digits.
///
/// Both operands are extended to one digit more than the longer magnitude, so
/// the last digit holds only sign bits: it is zero or all ones for each operand
/// and therefore also for the result.
fn combine(left: Integer, right: Integer, operator: impl Fn(u32, u32) -> u32) -> Integer {
    let (left_negative, left) = left.into_limbs_and_sign();
    let (right_negative, right) = right.into_limbs_and_sign();
    let length = left.len().max(right.len()) + 1;
    let mut digits: Vec<u32> = twos_complement(left_negative, left, length)
        .into_iter()
        .zip(twos_complement(right_negative, right, length))
        .map(|(left, right)| operator(left, right))
        .collect();
    let negative = digits.last().is_some_and(|sign| *sign != 0);
    if negative {
        negate(&mut digits);
    }
    Integer::from_owned_limbs(negative, digits)
}

/// Return the `length` little-endian two's complement digits of a sign and magnitude.
fn twos_complement(negative: bool, mut digits: Vec<u32>, length: usize) -> Vec<u32> {
    digits.resize(length, 0);
    if negative {
        negate(&mut digits);
    }
    digits
}

/// Negate little-endian two's complement digits in place.
fn negate(digits: &mut [u32]) {
    let mut carry = true;
    for digit in digits {
        (*digit, carry) = (!*digit).overflowing_add(u32::from(carry));
    }
}
