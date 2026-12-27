#![expect(clippy::unwrap_used, reason = "tests fail directly on fixture errors")]
//! `COERCE` and `TYPEP` of ratios whose parts exceed the double range.

use ncl_object::{
    DoubleFloat, FunctionObject, Package, Runtime, ThreadContext, Word, double_value,
    make_bignum_from_limbs, make_ratio,
};
use ncl_types::{NumberKind, RealBound, TypeSpecifier, Value, typep};

/// 3 * 2^1100 / 2^1101, whose parts both exceed the double range.
fn huge_three_halves(ctx: &mut ThreadContext, runtime: &Runtime) -> Word {
    let mut limbs = vec![0; 34];
    limbs.push(3 << 12);
    let numerator: Word = make_bignum_from_limbs(ctx, runtime, false, &limbs)
        .unwrap()
        .into();
    limbs.truncate(34);
    limbs.push(1 << 13);
    let denominator: Word = make_bignum_from_limbs(ctx, runtime, false, &limbs)
        .unwrap()
        .into();
    make_ratio(ctx, runtime, numerator, denominator)
        .unwrap()
        .into()
}

#[test]
fn coerce_rounds_a_ratio_with_huge_parts_to_a_double() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_types::register(&runtime, &mut ctx).unwrap();
    ncl_types::builtins::register(&runtime, &mut ctx).unwrap();
    let ratio = huge_three_halves(&mut ctx, &runtime);
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP").unwrap();
    let (double_float, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "DOUBLE-FLOAT")
        .unwrap();
    let coerce = runtime.function(&mut ctx, "COMMON-LISP", "COERCE").unwrap();
    let coerce = FunctionObject::try_from(coerce).unwrap();

    let result = runtime
        .call_builtin(&mut ctx, coerce, &[ratio, double_float])
        .unwrap();

    let value = double_value(&ctx, DoubleFloat::from_word(result)).unwrap();
    assert_eq!(value.to_bits(), 1.5_f64.to_bits());
}

#[test]
fn typep_places_a_ratio_with_huge_parts_in_its_numeric_range() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let ratio = huge_three_halves(&mut ctx, &runtime);
    let range = |low, high| TypeSpecifier::NumberRange {
        kind: NumberKind::Rational,
        low: RealBound::Inclusive(Value::Integer(low)),
        high: RealBound::Inclusive(Value::Integer(high)),
    };

    assert!(typep(&mut ctx, &runtime, ratio, &range(1, 2)).unwrap());
    assert!(!typep(&mut ctx, &runtime, ratio, &range(2, 3)).unwrap());
}
