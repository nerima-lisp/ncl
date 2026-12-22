#![expect(
    clippy::unwrap_used,
    reason = "tests assert on exact rational and comparison behavior"
)]
//! Regression tests for arbitrary-precision exact arithmetic and comparisons.

use ncl_object::{
    Bignum, FunctionObject, ObjectError, ObjectRef, Ratio, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, make_bignum_from_limbs, make_complex, make_double,
    make_ratio, ratio_denominator, ratio_numerator,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime).unwrap();
    ncl_lib_numbers::register(&runtime).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function =
        FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn boolean(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> bool {
    call(runtime, ctx, name, args).unwrap() == Word::TRUE
}

fn limbs_integer(ctx: &mut ThreadContext, runtime: &Runtime, limbs: &[u32]) -> Word {
    make_bignum_from_limbs(ctx, runtime, false, limbs)
        .unwrap()
        .into()
}

fn ratio_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    numerator: Word,
    denominator: Word,
) -> Word {
    make_ratio(ctx, runtime, numerator, denominator)
        .unwrap()
        .into()
}

fn assert_integer(ctx: &ThreadContext, value: Word, expected_limbs: &[u32]) {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) => {
            assert!(value >= 0);
            assert_eq!(expected_limbs, &[u32::try_from(value).unwrap()]);
        }
        ObjectRef::Bignum(value) => {
            let value = Bignum::from_word(value);
            assert!(!bignum_sign(ctx, value).unwrap());
            assert_eq!(bignum_limbs(ctx, value).unwrap(), expected_limbs);
        }
        other => panic!("expected an integer, got {other:?}"),
    }
}

fn ratio_parts(ctx: &ThreadContext, value: Word) -> (Word, Word) {
    let ObjectRef::Ratio(object) = classify_object(ctx, value) else {
        panic!("expected a ratio, got {:?}", classify_object(ctx, value));
    };
    let object = Ratio::from_word(object);
    (
        ratio_numerator(ctx, object).unwrap(),
        ratio_denominator(ctx, object).unwrap(),
    )
}

#[test]
fn bignum_ratios_support_exact_arithmetic_and_predicates() {
    let (runtime, mut ctx) = setup();
    let two_to_127 = limbs_integer(&mut ctx, &runtime, &[0, 0, 0, 0x8000_0000]);
    let ratio = ratio_word(&mut ctx, &runtime, two_to_127, Word::fixnum(3));
    let one = Word::fixnum(1);
    let three = Word::fixnum(3);

    assert!(boolean(&runtime, &mut ctx, "RATIONALP", &[ratio]));
    assert!(boolean(&runtime, &mut ctx, "NUMBERP", &[ratio]));
    assert!(boolean(&runtime, &mut ctx, "REALP", &[ratio]));
    assert!(boolean(&runtime, &mut ctx, "PLUSP", &[ratio]));
    assert!(!boolean(&runtime, &mut ctx, "MINUSP", &[ratio]));

    let sum = call(&runtime, &mut ctx, "+", &[ratio, one]).unwrap();
    let (numerator, denominator) = ratio_parts(&ctx, sum);
    assert_integer(&ctx, numerator, &[3, 0, 0, 0x8000_0000]);
    assert_integer(&ctx, denominator, &[3]);

    let difference = call(&runtime, &mut ctx, "-", &[ratio, ratio]).unwrap();
    assert_eq!(classify_object(&ctx, difference), ObjectRef::Fixnum(0));

    let product = call(&runtime, &mut ctx, "*", &[ratio, three]).unwrap();
    assert_integer(&ctx, product, &[0, 0, 0, 0x8000_0000]);

    let quotient = call(&runtime, &mut ctx, "/", &[ratio, Word::fixnum(2)]).unwrap();
    let (numerator, denominator) = ratio_parts(&ctx, quotient);
    assert_integer(&ctx, numerator, &[0, 0, 0, 0x4000_0000]);
    assert_integer(&ctx, denominator, &[3]);

    assert!(boolean(&runtime, &mut ctx, "=", &[ratio, ratio]));
    assert!(boolean(&runtime, &mut ctx, "<", &[one, ratio]));
    assert!(!boolean(&runtime, &mut ctx, "<", &[ratio, one]));

    let copy = ratio_word(&mut ctx, &runtime, two_to_127, three);
    assert!(boolean(&runtime, &mut ctx, "EQL", &[ratio, copy]));
}

#[test]
fn float_comparisons_use_exact_values_and_reject_nan_equality() {
    let (runtime, mut ctx) = setup();
    let third = ratio_word(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(3));
    let rounded_third = make_double(&mut ctx, &runtime, 1.0 / 3.0).unwrap().into();
    let half = ratio_word(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2));
    let rounded_half = make_double(&mut ctx, &runtime, 0.5).unwrap().into();
    let nan = make_double(&mut ctx, &runtime, f64::NAN).unwrap().into();
    let negative_zero = make_double(&mut ctx, &runtime, -0.0).unwrap().into();

    assert!(!boolean(&runtime, &mut ctx, "=", &[third, rounded_third]));
    assert!(boolean(&runtime, &mut ctx, ">", &[third, rounded_third]));
    assert!(boolean(&runtime, &mut ctx, "=", &[half, rounded_half]));
    assert!(boolean(
        &runtime,
        &mut ctx,
        "=",
        &[negative_zero, Word::fixnum(0)]
    ));

    assert!(!boolean(&runtime, &mut ctx, "=", &[nan, nan]));
    assert!(boolean(&runtime, &mut ctx, "/=", &[nan, nan]));
    assert!(!boolean(&runtime, &mut ctx, "<", &[nan, Word::fixnum(1)]));
    assert!(!boolean(&runtime, &mut ctx, "<=", &[nan, nan]));
    assert!(!boolean(&runtime, &mut ctx, "PLUSP", &[nan]));
}

#[test]
fn complex_equality_uses_both_components_and_ordering_rejects_complex() {
    let (runtime, mut ctx) = setup();
    let non_real = make_complex(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(1))
        .unwrap()
        .into();
    let real_valued = make_complex(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(0))
        .unwrap()
        .into();

    assert!(!boolean(
        &runtime,
        &mut ctx,
        "=",
        &[non_real, Word::fixnum(1)]
    ));
    assert!(boolean(
        &runtime,
        &mut ctx,
        "=",
        &[real_valued, Word::fixnum(1)]
    ));
    assert!(boolean(
        &runtime,
        &mut ctx,
        "/=",
        &[non_real, Word::fixnum(1)]
    ));
    assert!(matches!(
        call(&runtime, &mut ctx, "<", &[non_real, Word::fixnum(2)]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        call(&runtime, &mut ctx, "MAX", &[non_real, Word::fixnum(2)]),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn tiny_ratios_are_nonzero_predicates_without_float_conversion() {
    let (runtime, mut ctx) = setup();
    let mut denominator_limbs = vec![0_u32; 34];
    denominator_limbs[33] = 1 << 19;
    let denominator = limbs_integer(&mut ctx, &runtime, &denominator_limbs);
    let tiny = ratio_word(&mut ctx, &runtime, Word::fixnum(1), denominator);

    assert!(!boolean(&runtime, &mut ctx, "ZEROP", &[tiny]));
    assert!(boolean(&runtime, &mut ctx, "PLUSP", &[tiny]));
    assert!(!boolean(&runtime, &mut ctx, "MINUSP", &[tiny]));
}
