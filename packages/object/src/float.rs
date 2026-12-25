//! Correctly rounded conversion of real numbers to binary64.

use core::cmp::Ordering;

mod exact;
pub use exact::ExactReal;

use crate::{
    Bignum, DoubleFloat, ObjectError, ObjectRef, Ratio, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object, double_value, ratio_denominator, ratio_numerator,
};

/// Round the quotient of two little-endian magnitudes to the nearest double, ties to even.
///
/// Quotients beyond the double range become signed infinity or signed zero.
/// Returns `None` when the denominator is zero.
#[must_use]
pub fn ratio_to_f64(negative: bool, numerator: &[u32], denominator: &[u32]) -> Option<f64> {
    if let (Some(numerator), Some(denominator)) = (exact_f64(numerator), exact_f64(denominator)) {
        // Both operands are exact, so IEEE division rounds only once.
        return (denominator != 0.0).then(|| {
            let quotient = numerator / denominator;
            if negative { -quotient } else { quotient }
        });
    }
    let numerator = trimmed(numerator.to_vec());
    let denominator = trimmed(denominator.to_vec());
    if denominator.is_empty() {
        return None;
    }
    let sign = u64::from(negative) << 63;
    let zero = f64::from_bits(sign);
    let infinity = f64::from_bits(sign | f64::INFINITY.to_bits());
    if numerator.is_empty() {
        return Some(zero);
    }
    let mut exponent = bit_length(&numerator).saturating_sub(bit_length(&denominator));
    if exponent > 1024 {
        return Some(infinity);
    }
    if exponent < -1075 {
        return Some(zero);
    }
    let distance = exponent.unsigned_abs();
    let ordering = if exponent >= 0 {
        compare(&numerator, &shifted(&denominator, distance))
    } else {
        compare(&shifted(&numerator, distance), &denominator)
    };
    if ordering == Ordering::Less {
        exponent -= 1;
    }
    if exponent > 1023 {
        return Some(infinity);
    }
    let shift = if exponent < -1022 {
        1074
    } else {
        52 - exponent
    };
    let distance = shift.unsigned_abs();
    let (mut remainder, divisor) = if shift >= 0 {
        (shifted(&numerator, distance), denominator)
    } else {
        (numerator, shifted(&denominator, distance))
    };
    // The scaling above keeps the quotient below 2^53.
    let mut fraction = 0_u64;
    for bit in (0..53_u64).rev() {
        let step = shifted(&divisor, bit);
        if compare(&remainder, &step) != Ordering::Less {
            remainder = difference(remainder, &step);
            fraction |= 1 << bit;
        }
    }
    let rounding = compare(&shifted(&remainder, 1), &divisor);
    if rounding == Ordering::Greater || (rounding == Ordering::Equal && fraction & 1 != 0) {
        fraction += 1;
    }
    if exponent < -1022 {
        return Some(f64::from_bits(sign | fraction));
    }
    if fraction == 1 << 53 {
        fraction >>= 1;
        exponent += 1;
    }
    let biased = (exponent + 1023).unsigned_abs();
    Some(f64::from_bits(
        sign | (biased << 52) | (fraction - (1 << 52)),
    ))
}

/// Convert a fixnum, bignum, ratio, or double-float to the nearest double.
///
/// # Errors
/// Returns a type error for other objects and for ratios without a nonzero
/// integer denominator and an integer numerator.
pub fn real_to_f64(ctx: &ThreadContext, word: Word) -> Result<f64, ObjectError> {
    let (negative, numerator, denominator) = match classify_object(ctx, word) {
        ObjectRef::DoubleFloat(_) => return double_value(ctx, DoubleFloat::from_word(word)),
        ObjectRef::Fixnum(value) => return Ok(nearest_f64(value)),
        _ => rational_parts(ctx, word)?, // check-added-lines: allow(wildcard) rational_parts rejects every other kind
    };
    ratio_to_f64(negative, &numerator, &denominator).ok_or(ObjectError::TypeError)
}

/// The nearest double, ties to even.
fn nearest_f64(value: i64) -> f64 {
    let [b0, b1, b2, b3, b4, b5, b6, b7] = value.to_le_bytes();
    let high = i32::from_le_bytes([b4, b5, b6, b7]);
    let low = u32::from_le_bytes([b0, b1, b2, b3]);
    // Both terms are exact, so the fused sum rounds only once.
    f64::from(high).mul_add(4_294_967_296.0, f64::from(low))
}

/// The magnitude as a double, or `None` above 2^53 where integers stop being exact.
fn exact_f64(mut limbs: &[u32]) -> Option<f64> {
    while let [rest @ .., 0] = limbs {
        limbs = rest;
    }
    let value = match *limbs {
        [] => 0,
        [low] => i64::from(low),
        [low, high] => i64::try_from(u64::from(high) << 32 | u64::from(low)).ok()?,
        [_, _, _, ..] => return None,
    };
    (value <= 1 << 53).then(|| nearest_f64(value))
}

/// The sign, numerator magnitude, and denominator magnitude of a rational.
fn rational_parts(
    ctx: &ThreadContext,
    word: Word,
) -> Result<(bool, Vec<u32>, Vec<u32>), ObjectError> {
    if matches!(classify_object(ctx, word), ObjectRef::Ratio(_)) {
        let ratio = Ratio::from_word(word);
        let (negative, numerator) = magnitude(ctx, ratio_numerator(ctx, ratio)?)?;
        let (flipped, denominator) = magnitude(ctx, ratio_denominator(ctx, ratio)?)?;
        return Ok((negative != flipped, numerator, denominator));
    }
    let (negative, numerator) = magnitude(ctx, word)?;
    Ok((negative, numerator, vec![1]))
}

fn magnitude(ctx: &ThreadContext, word: Word) -> Result<(bool, Vec<u32>), ObjectError> {
    let kind = classify_object(ctx, word);
    if let ObjectRef::Fixnum(value) = kind {
        let magnitude = value.unsigned_abs();
        let limbs = [magnitude & u64::from(u32::MAX), magnitude >> 32];
        return Ok((value < 0, limbs.into_iter().map(low_limb).collect()));
    }
    let ObjectRef::Bignum(_) = kind else {
        return Err(ObjectError::TypeError);
    };
    let bignum = Bignum::from_word(word);
    Ok((bignum_sign(ctx, bignum)?, bignum_limbs(ctx, bignum)?))
}

fn low_limb(value: u64) -> u32 {
    u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX)
}

fn trimmed(mut limbs: Vec<u32>) -> Vec<u32> {
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
    limbs
}

fn bit_length(limbs: &[u32]) -> i64 {
    let unused = limbs.last().copied().map_or(0, u32::leading_zeros);
    let total = i64::try_from(limbs.len()).unwrap_or(i64::MAX);
    total.saturating_mul(32).saturating_sub(i64::from(unused))
}

fn shifted(limbs: &[u32], bits: u64) -> Vec<u32> {
    let mut result = vec![0; usize::try_from(bits / 32).unwrap_or(usize::MAX)];
    let mut carry = 0_u64;
    for &limb in limbs {
        let wide = (u64::from(limb) << (bits % 32)) | carry;
        result.push(low_limb(wide));
        carry = wide >> 32;
    }
    result.push(low_limb(carry));
    trimmed(result)
}

fn compare(left: &[u32], right: &[u32]) -> Ordering {
    left.len()
        .cmp(&right.len())
        .then_with(|| left.iter().rev().cmp(right.iter().rev()))
}

/// Subtract `right` from a `left` that is at least as large.
fn difference(mut left: Vec<u32>, right: &[u32]) -> Vec<u32> {
    let mut borrow = false;
    for (index, limb) in left.iter_mut().enumerate() {
        let subtrahend = right.get(index).copied().unwrap_or(0);
        let (partial, first) = limb.overflowing_sub(subtrahend);
        let (result, second) = partial.overflowing_sub(u32::from(borrow));
        *limb = result;
        borrow = first || second;
    }
    trimmed(left)
}
