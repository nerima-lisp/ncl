#![expect(clippy::unwrap_used, reason = "tests fail directly on fixture errors")]
//! Rounding behavior of the shared real-to-double conversion.

use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, make_bignum_from_limbs, make_double, make_ratio,
    ratio_to_f64, real_to_f64,
};

fn limbs(value: u64, shift: usize) -> Vec<u32> {
    let mut result = vec![0; shift / 32];
    let mut rest = u128::from(value) << (shift % 32);
    while rest != 0 {
        result.push(u32::try_from(rest & u128::from(u32::MAX)).unwrap());
        rest >>= 32;
    }
    result
}

fn bits(negative: bool, numerator: &[u32], denominator: &[u32]) -> u64 {
    ratio_to_f64(negative, numerator, denominator)
        .unwrap()
        .to_bits()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "operands below 2^53 convert exactly, so IEEE division is the oracle"
)]
fn oracle(numerator: u64, denominator: u64) -> f64 {
    numerator as f64 / denominator as f64
}

#[test]
fn quotients_match_ieee_division_at_any_common_scale() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |width: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> (11 + width % 53)).max(1)
    };
    for round in 0..4000 {
        let (numerator, denominator) = (next(round), next(round / 3));
        let expected = oracle(numerator, denominator).to_bits();
        for scale in [0, 31, 1100] {
            let numerator = limbs(numerator, scale);
            let denominator = limbs(denominator, scale);
            assert_eq!(bits(false, &numerator, &denominator), expected);
        }
    }
}

#[test]
fn extremes_saturate_and_ties_round_to_even() {
    let one = [1];
    let largest = limbs((1 << 53) - 1, 971);
    assert_eq!(bits(false, &largest, &one), f64::MAX.to_bits());
    assert_eq!(
        bits(true, &limbs(1, 1024), &one),
        f64::NEG_INFINITY.to_bits()
    );
    assert_eq!(bits(false, &limbs(1, 4000), &one), f64::INFINITY.to_bits());
    assert_eq!(
        bits(false, &limbs((1 << 54) - 1, 970), &one),
        f64::INFINITY.to_bits()
    );
    assert_eq!(bits(false, &one, &limbs(1, 1074)), 1);
    assert_eq!(bits(false, &one, &limbs(1, 1075)), 0);
    assert_eq!(bits(false, &[3], &limbs(1, 1076)), 1);
    assert_eq!(bits(true, &one, &limbs(1, 4000)), (-0.0_f64).to_bits());
    assert_eq!(bits(true, &[0], &one), (-0.0_f64).to_bits());
    assert_eq!(
        bits(false, &limbs((1 << 53) + 1, 0), &one),
        2.0_f64.powi(53).to_bits()
    );
    assert_eq!(
        bits(false, &limbs((1 << 53) + 3, 0), &one),
        (2.0_f64.powi(53) + 4.0).to_bits()
    );
    assert_eq!(
        bits(false, &limbs((1 << 54) - 1, 0), &one),
        2.0_f64.powi(54).to_bits()
    );
    assert!(ratio_to_f64(false, &one, &[0, 0]).is_none());
}

/// Scaling both parts by 2^1100 keeps the quotient and forces the long division.
fn long_division_bits(negative: bool, numerator: u64, denominator: u64) -> u64 {
    bits(negative, &limbs(numerator, 1100), &limbs(denominator, 1100))
}

#[test]
fn single_division_agrees_with_long_division_at_the_exact_limit() {
    const LIMIT: u64 = 1 << 53;
    let edges = [1, 2, 3, 7, u64::from(u32::MAX), 1 << 32];
    let limits = [LIMIT - 1, LIMIT, LIMIT + 1, LIMIT + 3];
    for left in edges.into_iter().chain(limits) {
        for right in edges.into_iter().chain(limits) {
            for negative in [false, true] {
                assert_eq!(
                    bits(negative, &limbs(left, 0), &limbs(right, 0)),
                    long_division_bits(negative, left, right),
                    "{negative} {left}/{right}"
                );
            }
        }
    }
    assert_eq!(bits(true, &[], &[1]), (-0.0_f64).to_bits());
    assert_eq!(bits(false, &[6, 0, 0], &[3, 0]), 2.0_f64.to_bits());
    assert!(ratio_to_f64(false, &[], &[]).is_none());
    assert!(ratio_to_f64(false, &limbs(1, 100), &[]).is_none());
}

#[test]
fn fixnums_round_like_the_long_division() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let magnitudes = [
        0,
        1,
        (1 << 53) - 1,
        1 << 53,
        (1 << 53) + 1,
        (1 << 53) + 3,
        (1 << 54) - 1,
        (1 << 60) + (1 << 7),
        (1 << 60) + 3 * (1 << 7),
        (1 << 60) + (1 << 7) + 1,
        (1 << 62) - 1,
    ];
    for magnitude in magnitudes {
        let value = i64::try_from(magnitude).unwrap();
        for (signed, negative) in [(value, false), (-value, true)] {
            let actual = real_to_f64(&ctx, Word::fixnum(signed)).unwrap().to_bits();
            let expected = long_division_bits(negative && magnitude != 0, magnitude, 1);
            assert_eq!(actual, expected, "{signed}");
        }
    }
    let lowest = real_to_f64(&ctx, Word::fixnum(-(1 << 62))).unwrap();
    assert_eq!(
        lowest.to_bits(),
        long_division_bits(true, 1 << 62, 1),
        "lowest fixnum"
    );
}

#[test]
fn real_objects_convert_and_other_objects_are_type_errors() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let huge: Word = make_bignum_from_limbs(&mut ctx, &runtime, true, &limbs(3, 1100))
        .unwrap()
        .into();
    let twice: Word = make_bignum_from_limbs(&mut ctx, &runtime, false, &limbs(1, 1101))
        .unwrap()
        .into();
    let ratio = make_ratio(&mut ctx, &runtime, huge, twice).unwrap().into();
    let half = make_double(&mut ctx, &runtime, 0.5).unwrap().into();
    for (word, expected) in [
        (ratio, -1.5),
        (half, 0.5),
        (Word::fixnum(-(1 << 40)), -(2.0_f64.powi(40))),
        (huge, f64::NEG_INFINITY),
    ] {
        let value = real_to_f64(&ctx, word).unwrap();
        assert_eq!(value.to_bits(), expected.to_bits());
    }
    let zero_denominator = make_ratio(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(0))
        .unwrap()
        .into();
    for word in [Word::NIL, zero_denominator] {
        assert!(matches!(
            real_to_f64(&ctx, word),
            Err(ObjectError::TypeError)
        ));
    }
}
