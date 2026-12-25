//! Lehmer's greatest common divisor checked against Euclid's long divisions.

use super::BigInteger;

/// The algorithm Lehmer's method replaced.
fn euclid(mut x: Vec<u32>, mut y: Vec<u32>) -> Vec<u32> {
    while !y.is_empty() {
        let Some((_, remainder)) = BigInteger::div_rem_abs(&x, &y) else {
            panic!("no remainder for {x:?} / {y:?}");
        };
        x = core::mem::replace(&mut y, remainder);
    }
    x
}

fn check(x: &[u32], y: &[u32]) {
    let expected = euclid(x.to_vec(), y.to_vec());
    assert_eq!(
        BigInteger::gcd_abs(x.to_vec(), y.to_vec()),
        Some(expected),
        "{x:?} {y:?}"
    );
}

const EDGES: [u32; 6] = [0, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_fffe, u32::MAX];

fn magnitudes(max_len: u32) -> Vec<Vec<u32>> {
    let mut all = vec![Vec::new()];
    let mut previous = vec![Vec::new()];
    for _ in 0..max_len {
        previous = previous
            .iter()
            .flat_map(|low: &Vec<u32>| {
                EDGES.iter().map(move |limb| {
                    let mut next = low.clone();
                    next.push(*limb);
                    next
                })
            })
            .collect();
        all.extend(previous.iter().filter(|v| v.last() != Some(&0)).cloned());
    }
    all
}

#[test]
fn gcd_matches_euclid_at_limb_boundaries() {
    let values = magnitudes(4);
    for x in &values {
        for y in &values {
            check(x, y);
        }
    }
}

/// Unrelated words of every length up to twelve limbs, with and without a long
/// common factor.
#[test]
fn gcd_matches_euclid_on_long_operands() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut magnitude = |len: u64| -> Vec<u32> {
        let mut limbs = (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                u32::try_from(seed >> 32).unwrap_or(0)
            })
            .collect();
        BigInteger::normalize(&mut limbs);
        limbs
    };
    let big = |limbs: Vec<u32>| BigInteger {
        negative: false,
        limbs,
    };
    for x_len in 0..=12 {
        for y_len in 0..=12 {
            let x = magnitude(x_len);
            let y = magnitude(y_len);
            check(&x, &y);
            let factor = big(magnitude(5));
            let (Some(x), Some(y)) = (big(x).mul(&factor), big(y).mul(&factor)) else {
                panic!("product overflow");
            };
            check(&x.limbs, &y.limbs);
        }
    }
}

/// Consecutive Fibonacci numbers take the most Euclidean steps, all with
/// quotient one.
#[test]
fn gcd_matches_euclid_on_fibonacci_pairs() {
    let mut previous = BigInteger::from_i128(0);
    let mut current = BigInteger::from_i128(1);
    for _ in 0..600 {
        let Some(next) = previous.add(&current) else {
            panic!("sum overflow");
        };
        previous = core::mem::replace(&mut current, next);
        check(&current.limbs, &previous.limbs);
    }
}
