#![expect(clippy::unwrap_used, reason = "numeric builtin assertions")]
//! Tests for transcendental numeric builtins and complex results.

use ncl_object::{
    ObjectRef, Ratio, Runtime, ThreadContext, Word, classify_object, complex_imag, complex_real,
    double_value, make_complex, make_double, make_ratio, ratio_denominator, ratio_numerator,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    runtime
        .call_builtin(
            ctx,
            ncl_object::FunctionObject::try_from(function).unwrap(),
            args,
        )
        .unwrap()
}

fn real(ctx: &ThreadContext, value: Word) -> f64 {
    let ObjectRef::DoubleFloat(value) = classify_object(ctx, value) else {
        panic!("expected double-float")
    };
    double_value(ctx, ncl_object::DoubleFloat::from_word(value)).unwrap()
}

fn pair(ctx: &ThreadContext, value: Word) -> (f64, f64) {
    let ObjectRef::Complex(value) = classify_object(ctx, value) else {
        panic!("expected complex")
    };
    let value = ncl_object::Complex::from_word(value);
    let real_value = complex_real(ctx, value).unwrap();
    let imag_value = complex_imag(ctx, value).unwrap();
    (real(ctx, real_value), real(ctx, imag_value))
}

fn complex(ctx: &mut ThreadContext, runtime: &Runtime, real: f64, imag: f64) -> Word {
    let real = make_double(ctx, runtime, real).unwrap().into();
    let imag = make_double(ctx, runtime, imag).unwrap().into();
    make_complex(ctx, runtime, real, imag).unwrap().into()
}

fn close(actual: f64, expected: f64) {
    let tolerance = 2.0e-13_f64.max(2.0e-13 * expected.abs());
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} != {expected}"
    );
}

fn close_pair(actual: (f64, f64), expected: (f64, f64)) {
    close(actual.0, expected.0);
    close(actual.1, expected.1);
}

fn call_real(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> f64 {
    let result = call(runtime, ctx, name, args);
    real(ctx, result)
}

fn call_pair(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> (f64, f64) {
    let result = call(runtime, ctx, name, args);
    pair(ctx, result)
}

#[test]
fn real_functions_match_f64_with_optional_log_and_atan() {
    let (runtime, mut ctx) = setup();
    let one = Word::fixnum(1);
    close(call_real(&runtime, &mut ctx, "EXP", &[one]), 1.0_f64.exp());
    // An integer base raised to an integer exponent is exact (see
    // `expt_is_exact_for_integer_and_rational_bases_and_falls_back_to_float`
    // below), so it is not routed through `call_real`'s double-float check.
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "EXPT",
            &[Word::fixnum(2), Word::fixnum(10)],
        ),
        Word::fixnum(1024),
    );
    close(
        call_real(
            &runtime,
            &mut ctx,
            "LOG",
            &[Word::fixnum(8), Word::fixnum(2)],
        ),
        3.0,
    );
    close(
        call_real(&runtime, &mut ctx, "SQRT", &[Word::fixnum(9)]),
        3.0,
    );
    let half = make_double(&mut ctx, &runtime, 0.5).unwrap().into();
    for (name, expected) in [
        ("SIN", 0.5_f64.sin()),
        ("COS", 0.5_f64.cos()),
        ("TAN", 0.5_f64.tan()),
        ("SINH", 0.5_f64.sinh()),
        ("COSH", 0.5_f64.cosh()),
        ("TANH", 0.5_f64.tanh()),
        ("ASIN", 0.5_f64.asin()),
        ("ACOS", 0.5_f64.acos()),
        ("ATAN", 0.5_f64.atan()),
    ] {
        close(call_real(&runtime, &mut ctx, name, &[half]), expected);
    }
    close(
        call_real(
            &runtime,
            &mut ctx,
            "ATAN",
            &[Word::fixnum(1), Word::fixnum(1)],
        ),
        std::f64::consts::FRAC_PI_4,
    );
}

#[test]
fn real_functions_match_zero_and_one_identities() {
    let (runtime, mut ctx) = setup();
    let zero = Word::fixnum(0);
    let one = Word::fixnum(1);
    for (name, input, expected) in [
        ("EXP", zero, 1.0),
        ("LOG", one, 0.0),
        ("SIN", zero, 0.0),
        ("COS", zero, 1.0),
        ("TAN", zero, 0.0),
        ("ASIN", zero, 0.0),
        ("ACOS", one, 0.0),
        ("ATAN", zero, 0.0),
        ("SINH", zero, 0.0),
        ("COSH", zero, 1.0),
        ("TANH", zero, 0.0),
        ("ASINH", zero, 0.0),
        ("ACOSH", one, 0.0),
        ("ATANH", zero, 0.0),
    ] {
        close(call_real(&runtime, &mut ctx, name, &[input]), expected);
    }
}

#[test]
fn complex_branches_and_inverse_hyperbolics() {
    let (runtime, mut ctx) = setup();
    let z = complex(&mut ctx, &runtime, 0.3, -0.7);
    let expected = (0.3_f64, -0.7_f64);
    close_pair(
        call_pair(&runtime, &mut ctx, "EXP", &[z]),
        (
            expected.0.exp() * expected.1.cos(),
            expected.0.exp() * expected.1.sin(),
        ),
    );
    close_pair(
        call_pair(&runtime, &mut ctx, "SIN", &[z]),
        (
            expected.0.sin() * expected.1.cosh(),
            expected.0.cos() * expected.1.sinh(),
        ),
    );
    close_pair(
        call_pair(&runtime, &mut ctx, "COS", &[z]),
        (
            expected.0.cos() * expected.1.cosh(),
            -expected.0.sin() * expected.1.sinh(),
        ),
    );
    for (name, expected) in [
        ("TAN", (0.189_717_091_519_086_86, -0.639_835_930_263_18)),
        ("SINH", (0.232_909_967_312_626_84, -0.673_425_559_952_578_9)),
        ("COSH", (0.799_518_995_599_034_8, -0.196_177_359_161_461_2)),
        ("TANH", (0.469_705_165_967_558_07, -0.727_037_186_243_519_9)),
        ("ASIN", (0.245_732_006_101_079_7, -0.670_336_742_987_789_7)),
        ("ACOS", (1.325_064_320_693_816_9, 0.670_336_742_987_789_7)),
        ("ATAN", (0.480_035_181_202_844, -0.701_680_432_152_309_9)),
        ("ASINH", (0.385_590_987_318_174_9, -0.708_903_440_965_505_2)),
        ("ACOSH", (0.670_336_742_987_789_7, -1.325_064_320_693_816_9)),
        (
            "ATANH",
            (0.199_881_896_029_629_27, -0.639_669_766_158_514_8),
        ),
    ] {
        close_pair(call_pair(&runtime, &mut ctx, name, &[z]), expected);
    }
    let negative_one = complex(&mut ctx, &runtime, -1.0, 0.0);
    close_pair(
        call_pair(&runtime, &mut ctx, "SQRT", &[negative_one]),
        (0.0, 1.0),
    );
}

#[test]
fn signed_zero_infinities_and_real_domain_boundaries() {
    let (runtime, mut ctx) = setup();
    let negative_zero = make_double(&mut ctx, &runtime, -0.0).unwrap().into();
    let result = call_real(&runtime, &mut ctx, "SIN", &[negative_zero]);
    assert_eq!(result.to_bits(), (-0.0_f64).to_bits());
    let infinity = make_double(&mut ctx, &runtime, f64::INFINITY)
        .unwrap()
        .into();
    assert!(call_real(&runtime, &mut ctx, "EXP", &[infinity]).is_infinite());
    assert!(call_real(&runtime, &mut ctx, "LOG", &[infinity]).is_infinite());
    let negative = call(&runtime, &mut ctx, "LOG", &[Word::fixnum(-1)]);
    let negative = pair(&ctx, negative);
    assert_eq!(negative.0.to_bits(), 0.0_f64.to_bits());
    close(negative.1, std::f64::consts::PI);
    let root = call_pair(&runtime, &mut ctx, "SQRT", &[Word::fixnum(-1)]);
    close_pair(root, (0.0, 1.0));
}

fn ratio(ctx: &mut ThreadContext, runtime: &Runtime, numerator: i64, denominator: i64) -> Word {
    make_ratio(
        ctx,
        runtime,
        Word::fixnum(numerator),
        Word::fixnum(denominator),
    )
    .unwrap()
    .into()
}

fn as_ratio(ctx: &ThreadContext, value: Word) -> (Word, Word) {
    let ObjectRef::Ratio(value) = classify_object(ctx, value) else {
        panic!("expected ratio")
    };
    let value = Ratio::from_word(value);
    (
        ratio_numerator(ctx, value).unwrap(),
        ratio_denominator(ctx, value).unwrap(),
    )
}

#[test]
fn expt_is_exact_for_integer_and_rational_bases_and_falls_back_to_float() {
    let (runtime, mut ctx) = setup();
    // `2^100` overflows `i64` but fits the `i128` bignum representation this
    // crate uses, so it must stay an exact bignum, not a lossy float.
    let large = call(
        &runtime,
        &mut ctx,
        "EXPT",
        &[Word::fixnum(2), Word::fixnum(100)],
    );
    let ObjectRef::Bignum(_) = classify_object(&ctx, large) else {
        panic!("expected bignum result for (expt 2 100)")
    };
    // A rational base squares its numerator and denominator independently.
    let two_thirds = ratio(&mut ctx, &runtime, 2, 3);
    let result = call(&runtime, &mut ctx, "EXPT", &[two_thirds, Word::fixnum(2)]);
    assert_eq!(as_ratio(&ctx, result), (Word::fixnum(4), Word::fixnum(9)));
    // A negative exponent inverts the exact result into a ratio.
    let inverted = call(
        &runtime,
        &mut ctx,
        "EXPT",
        &[Word::fixnum(2), Word::fixnum(-2)],
    );
    assert_eq!(as_ratio(&ctx, inverted), (Word::fixnum(1), Word::fixnum(4)));
    // A float or complex operand still falls back to the transcendental path.
    let half: Word = make_double(&mut ctx, &runtime, 0.5).unwrap().into();
    close(
        call_real(&runtime, &mut ctx, "EXPT", &[Word::fixnum(2), half]),
        2.0_f64.sqrt(),
    );
}
