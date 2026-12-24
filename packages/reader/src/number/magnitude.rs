//! Unsigned integers wide enough for any digit string, and their common divisors.

use std::cmp::Ordering;

use super::digit_value;

/// The low 32 bits of `value`.
const fn low_limb(value: u64) -> u32 {
    let [a, b, c, d, _, _, _, _] = value.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

/// An unsigned integer as little-endian limbs with no leading zero limb, so
/// zero has no limbs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Magnitude(Vec<u32>);

impl Magnitude {
    /// The value of `digits`, which the caller has checked are digits in `base`.
    pub(super) fn from_digits(digits: &[char], base: u32) -> Self {
        let mut limbs = Vec::new();
        for digit in digits.iter().filter_map(|ch| digit_value(*ch, base)) {
            let mut carry = u64::from(digit);
            for limb in &mut limbs {
                let value = u64::from(*limb) * u64::from(base) + carry;
                *limb = low_limb(value);
                carry = value >> 32;
            }
            if carry != 0 {
                limbs.push(low_limb(carry));
            }
        }
        Self(limbs)
    }

    pub(super) fn limbs(&self) -> &[u32] {
        &self.0
    }

    pub(super) const fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn is_one(&self) -> bool {
        self.0 == [1]
    }

    /// The value when it fits in 64 bits.
    pub(super) fn to_u64(&self) -> Option<u64> {
        match self.0.as_slice() {
            [] => Some(0),
            [low] => Some(u64::from(*low)),
            [low, high] => Some(u64::from(*low) | (u64::from(*high) << 32)),
            [_, _, _, ..] => None,
        }
    }

    /// Divide `self` and `other`, both nonzero, by their greatest common divisor.
    pub(super) fn reduce(&self, other: &Self) -> (Self, Self) {
        let divisor = self.clone().gcd(other.clone());
        (self.quotient(&divisor), other.quotient(&divisor))
    }

    /// Binary greatest common divisor of two nonzero values. The larger operand
    /// shrinks on every step, so the loop ends when they meet.
    fn gcd(mut self, mut other: Self) -> Self {
        let twos = self.trailing_zeros().min(other.trailing_zeros());
        self.shift_right(self.trailing_zeros());
        other.shift_right(other.trailing_zeros());
        loop {
            match self.compare(&other) {
                Ordering::Equal => break,
                Ordering::Less => std::mem::swap(&mut self, &mut other),
                Ordering::Greater => {}
            }
            self.subtract(&other);
            self.shift_right(self.trailing_zeros());
        }
        let (limbs, bits) = twos;
        self.0.splice(..0, std::iter::repeat_n(0, limbs));
        for _ in 0..bits {
            self.push_low_bit(false);
        }
        self
    }

    /// Long division by a nonzero `divisor`, one bit at a time from the top.
    fn quotient(&self, divisor: &Self) -> Self {
        if divisor.is_one() {
            return self.clone();
        }
        let mut quotient = Self(Vec::new());
        let mut remainder = Self(Vec::new());
        for limb in self.0.iter().rev() {
            for bit in (0..u32::BITS).rev() {
                remainder.push_low_bit((limb >> bit) & 1 == 1);
                let divides = remainder.compare(divisor) != Ordering::Less;
                if divides {
                    remainder.subtract(divisor);
                }
                quotient.push_low_bit(divides);
            }
        }
        quotient
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }

    /// Subtract `other`, which must not exceed `self`.
    fn subtract(&mut self, other: &Self) {
        let mut borrow = false;
        let subtrahend = other.0.iter().copied().chain(std::iter::repeat(0));
        for (limb, amount) in self.0.iter_mut().zip(subtrahend) {
            let (value, wrapped) = limb.overflowing_sub(amount);
            let (value, wrapped_again) = value.overflowing_sub(u32::from(borrow));
            *limb = value;
            borrow = wrapped || wrapped_again;
        }
        self.trim();
    }

    /// Double the value and add `bit`.
    fn push_low_bit(&mut self, bit: bool) {
        let mut carry = u32::from(bit);
        for limb in &mut self.0 {
            let next = *limb >> (u32::BITS - 1);
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if carry != 0 {
            self.0.push(carry);
        }
    }

    /// The number of zero limbs, then of zero bits, below the lowest set bit.
    fn trailing_zeros(&self) -> (usize, u32) {
        let limbs = self.0.iter().take_while(|limb| **limb == 0).count();
        let bits = self.0.get(limbs).map_or(0, |limb| limb.trailing_zeros());
        (limbs, bits)
    }

    fn shift_right(&mut self, (limbs, bits): (usize, u32)) {
        self.0.drain(..limbs);
        if bits == 0 {
            return;
        }
        let mut carry = 0;
        for limb in self.0.iter_mut().rev() {
            let next = *limb << (u32::BITS - bits);
            *limb = (*limb >> bits) | carry;
            carry = next;
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }
}
