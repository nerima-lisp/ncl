//! Magnitude division checked at every limb boundary.

use super::BigInteger;
use core::cmp::Ordering;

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

/// Every pair of limb-boundary magnitudes, which includes the rare add-back
/// step, checked against multiplication and addition.
#[test]
fn division_rebuilds_the_dividend_at_limb_boundaries() {
    let divisors = magnitudes(3);
    for numerator in magnitudes(5) {
        for divisor in &divisors {
            let result = BigInteger::div_rem_abs(&numerator, divisor);
            if divisor.is_empty() {
                assert_eq!(result, None);
                continue;
            }
            let Some((quotient, remainder)) = result else {
                panic!("no result for {numerator:?} / {divisor:?}");
            };
            assert_eq!(BigInteger::cmp_abs(&remainder, divisor), Ordering::Less);
            assert_ne!(quotient.last(), Some(&0));
            assert_ne!(remainder.last(), Some(&0));
            let magnitude = |limbs: Vec<u32>| BigInteger {
                negative: false,
                limbs,
            };
            let rebuilt = magnitude(quotient)
                .mul(&magnitude(divisor.clone()))
                .and_then(|product| product.add(&magnitude(remainder)));
            assert_eq!(
                rebuilt,
                Some(magnitude(numerator.clone())),
                "{numerator:?} / {divisor:?}"
            );
        }
    }
}
