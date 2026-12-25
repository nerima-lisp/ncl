//! Greatest common divisor by Lehmer's method (Knuth, TAOCP 4.5.2,
//! Algorithm L): the leading words decide several Euclidean steps at once, so
//! most steps need neither a long division nor a quotient.

use core::cmp::Ordering;

use super::BigInteger;

/// The Euclidean steps the leading words determine: the next pair is
/// `(a * x + b * y, c * x + d * y)`. `b == 0` means they determine none.
struct Cofactors {
    a: i128,
    b: i128,
    c: i128,
    d: i128,
}

impl Cofactors {
    /// `x >= y`, and `x` must be longer than 64 bits.
    fn leading(x: &[u32], y: &[u32]) -> Option<Self> {
        let top = x.last()?;
        let bits = x
            .len()
            .checked_mul(32)?
            .checked_sub(usize::try_from(top.leading_zeros()).ok()?)?;
        let shift = bits.checked_sub(63)?;
        let mut x = window(x, shift)?;
        let mut y = window(y, shift)?;
        let mut steps = Self {
            a: 1,
            b: 0,
            c: 0,
            d: 1,
        };
        // `y` decreases on every pass that does not leave the loop.
        while let (Some(low), Some(high)) = (
            (x + steps.a).checked_div(y + steps.c),
            (x + steps.b).checked_div(y + steps.d),
        ) {
            if low != high {
                break;
            }
            steps = Self {
                a: steps.c,
                b: steps.d,
                c: steps.a - low * steps.c,
                d: steps.b - low * steps.d,
            };
            (x, y) = (y, x - low * y);
        }
        Some(steps)
    }
}

/// The 63 bits of `limbs` starting at bit `shift`, where no higher bit of the
/// longer operand is set.
fn window(limbs: &[u32], shift: usize) -> Option<i128> {
    let first = shift / 32;
    let limb = |offset: usize| {
        let position = first.checked_add(offset)?;
        Some(u128::from(limbs.get(position).copied().unwrap_or(0)))
    };
    let value = limb(0)? | (limb(1)? << 32) | (limb(2)? << 64);
    i128::try_from(value >> (shift % 32)).ok()
}

/// `s * x + t * y`, which must be non-negative and no longer than `x`.
fn combine(x: &[u32], y: &[u32], s: i128, t: i128) -> Option<Vec<u32>> {
    let mut result = Vec::new();
    result.try_reserve_exact(x.len()).ok()?;
    let mut carry = 0_i128;
    for (index, limb) in x.iter().enumerate() {
        let other = y.get(index).copied().unwrap_or(0);
        let value = s * i128::from(*limb) + t * i128::from(other) + carry;
        result.push(u32::try_from(value & i128::from(u32::MAX)).ok()?);
        carry = value >> 32;
    }
    if carry != 0 {
        return None;
    }
    BigInteger::normalize(&mut result);
    Some(result)
}

impl BigInteger {
    /// The greatest common divisor of two canonical magnitudes.
    pub(in crate::arithmetic) fn gcd_abs(mut x: Vec<u32>, mut y: Vec<u32>) -> Option<Vec<u32>> {
        if Self::cmp_abs(&x, &y) == Ordering::Less {
            core::mem::swap(&mut x, &mut y);
        }
        // `x >= y` holds throughout, and `y` decreases on every pass.
        while y.len() > 2 {
            let steps = Cofactors::leading(&x, &y)?;
            if steps.b == 0 {
                let (_, remainder) = Self::div_rem_abs(&x, &y)?;
                x = core::mem::replace(&mut y, remainder);
            } else {
                let next = combine(&x, &y, steps.a, steps.b)?;
                y = combine(&x, &y, steps.c, steps.d)?;
                x = next;
            }
        }
        if y.is_empty() {
            return Some(x);
        }
        let (_, remainder) = Self::div_rem_abs(&x, &y)?;
        let divisor = Self::gcd_u128(Self::low_u128(&y)?, Self::low_u128(&remainder)?);
        Some(Self::magnitude_limbs(divisor))
    }

    /// The greatest common divisor of two machine magnitudes.
    pub(in crate::arithmetic) fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
        while b != 0 {
            if let (Ok(mut a), Ok(mut b)) = (u64::try_from(a), u64::try_from(b)) {
                while b != 0 {
                    (a, b) = (b, a % b);
                }
                return u128::from(a);
            }
            (a, b) = (b, a % b);
        }
        a
    }

    /// The canonical limbs of `value`.
    pub(in crate::arithmetic) fn magnitude_limbs(value: u128) -> Vec<u32> {
        let mut limbs = value
            .to_le_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| u32::from_le_bytes(*chunk))
            .collect();
        Self::normalize(&mut limbs);
        limbs
    }

    fn low_u128(limbs: &[u32]) -> Option<u128> {
        limbs.iter().rev().try_fold(0_u128, |value, limb| {
            value.checked_mul(1 << 32)?.checked_add(u128::from(*limb))
        })
    }
}
