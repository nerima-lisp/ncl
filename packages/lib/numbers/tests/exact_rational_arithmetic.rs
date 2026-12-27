#![expect(
    clippy::unwrap_used,
    reason = "tests assert on exact rational and comparison behavior"
)]
//! Regression tests for arbitrary-precision exact arithmetic and comparisons.

use ncl_conditions::ConditionIdentifier;
use ncl_object::{
    Bignum, FunctionObject, ObjectError, ObjectRef, Ratio, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, make_bignum_from_limbs, make_complex, make_double,
    make_ratio, ratio_denominator, ratio_numerator, slot_ref,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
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

fn assert_type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
    datum: Word,
    expected_type: &str,
) {
    assert!(
        matches!(call(runtime, ctx, name, args), Err(ObjectError::TypeError)),
        "{name}"
    );
    let condition = ctx.take_pending_condition().unwrap();
    let class = ncl_conditions::condition_class_of(ctx, condition).unwrap();
    let type_error = ConditionIdentifier::TypeError.class(ctx, runtime).unwrap();
    assert_eq!(class.as_word(), type_error.as_word(), "{name}");
    let condition = ncl_object::Instance::from_word(condition);
    assert_eq!(slot_ref(ctx, condition, 0).unwrap(), datum, "{name}");
    let package = runtime.ensure_package(ctx, "COMMON-LISP").unwrap();
    let (symbol, _) = ncl_object::Package::from_word(package)
        .intern(ctx, runtime, expected_type)
        .unwrap();
    assert_eq!(slot_ref(ctx, condition, 1).unwrap(), symbol, "{name}");
}

fn double(ctx: &ThreadContext, value: Word) -> f64 {
    let ObjectRef::DoubleFloat(value) = classify_object(ctx, value) else {
        panic!("expected a double, got {:?}", classify_object(ctx, value));
    };
    ncl_object::double_value(ctx, ncl_object::DoubleFloat::from_word(value)).unwrap()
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
    for name in ["<", "MAX"] {
        assert_type_error(
            &runtime,
            &mut ctx,
            name,
            &[non_real, Word::fixnum(2)],
            non_real,
            "REAL",
        );
    }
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

// 2^127 = 3q + 2, so the parts of 2^127/3 do not fit i128.
#[test]
fn ratios_beyond_i128_round_divide_and_convert() {
    const QUOTIENT: [u32; 4] = [0xAAAA_AAAA, 0xAAAA_AAAA, 0xAAAA_AAAA, 0x2AAA_AAAA];
    const NEXT: [u32; 4] = [0xAAAA_AAAB, 0xAAAA_AAAA, 0xAAAA_AAAA, 0x2AAA_AAAA];
    let (runtime, mut ctx) = setup();
    let numerator = limbs_integer(&mut ctx, &runtime, &[0, 0, 0, 0x8000_0000]);
    let ratio = ratio_word(&mut ctx, &runtime, numerator, Word::fixnum(3));
    let one = Word::fixnum(1);

    for (name, expected) in [
        ("FLOOR", QUOTIENT),
        ("TRUNCATE", QUOTIENT),
        ("CEILING", NEXT),
        ("ROUND", NEXT),
    ] {
        let result = call(&runtime, &mut ctx, name, &[ratio]).unwrap();
        assert_integer(&ctx, result, &expected);
    }
    let result = call(&runtime, &mut ctx, "FFLOOR", &[ratio]).unwrap();
    assert!((double(&ctx, result) - 2_f64.powi(127) / 3.0).abs() <= 0.0);
    for name in ["MOD", "REM"] {
        let result = call(&runtime, &mut ctx, name, &[ratio, one]).unwrap();
        let (numerator, denominator) = ratio_parts(&ctx, result);
        assert_integer(&ctx, numerator, &[2]);
        assert_integer(&ctx, denominator, &[3]);
    }
    let result = call(&runtime, &mut ctx, "FLOAT", &[ratio]).unwrap();
    assert!((double(&ctx, result) - 2_f64.powi(127) / 3.0).abs() <= 0.0);
    for name in ["RATIONAL", "RATIONALIZE"] {
        let result = call(&runtime, &mut ctx, name, &[ratio]).unwrap();
        assert!(boolean(&runtime, &mut ctx, "=", &[result, ratio]), "{name}");
    }

    let half = ratio_word(&mut ctx, &runtime, one, Word::fixnum(2));
    let tiny = call(&runtime, &mut ctx, "EXPT", &[half, Word::fixnum(200)]).unwrap();
    let result = call(&runtime, &mut ctx, "FLOAT", &[tiny]).unwrap();
    assert!((double(&ctx, result) - 2_f64.powi(-200)).abs() <= 0.0);
}

// 2^96 + 2^43 + 1 lies above the halfway point, so it rounds up to 2^96 + 2^44.
#[test]
fn transcendental_bignum_arguments_round_once() {
    let (runtime, mut ctx) = setup();
    let value = limbs_integer(&mut ctx, &runtime, &[1, 0x800, 0, 1]);
    let result = call(&runtime, &mut ctx, "SIN", &[value]).unwrap();
    let expected = (2_f64.powi(96) + 2_f64.powi(44)).sin();
    assert!((double(&ctx, result) - expected).abs() <= 0.0);
}

fn float(ctx: &mut ThreadContext, runtime: &Runtime, value: f64) -> Word {
    make_double(ctx, runtime, value).unwrap().into()
}

fn complex(ctx: &mut ThreadContext, runtime: &Runtime, real: Word, imag: Word) -> Word {
    make_complex(ctx, runtime, real, imag).unwrap().into()
}

fn power_of_two(ctx: &mut ThreadContext, runtime: &Runtime, exponent: i64) -> Word {
    let args = [Word::fixnum(2), Word::fixnum(exponent)];
    call(runtime, ctx, "EXPT", &args).unwrap()
}

#[test]
fn large_coprime_ratios_divide_and_order_exactly() {
    let (runtime, mut ctx) = setup();
    for exponent in [80, 1100] {
        let power = power_of_two(&mut ctx, &runtime, exponent);
        let next = call(&runtime, &mut ctx, "+", &[power, Word::fixnum(1)]).unwrap();
        let ratio = call(&runtime, &mut ctx, "/", &[power, next]).unwrap();
        let (zero, one) = (Word::fixnum(0), Word::fixnum(1));
        assert!(boolean(&runtime, &mut ctx, "<", &[zero, ratio, one]));
        assert!(!boolean(&runtime, &mut ctx, "=", &[ratio, one]));
    }
}

#[test]
fn float_contagion_converts_every_exact_kind() {
    let (runtime, mut ctx) = setup();
    let huge = power_of_two(&mut ctx, &runtime, 200);
    let half = ratio_word(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2));
    let quarter = float(&mut ctx, &runtime, 0.25);
    for (left, right, expected) in [
        (huge, quarter, 2.0_f64.powi(200)),
        (half, quarter, 0.75),
        (Word::fixnum(-3), quarter, -2.75),
    ] {
        let sum = call(&runtime, &mut ctx, "+", &[left, right]).unwrap();
        assert_eq!(double(&ctx, sum).to_bits(), expected.to_bits());
    }

    let mixed = complex(&mut ctx, &runtime, half, huge);
    let copy = complex(&mut ctx, &runtime, half, huge);
    assert!(boolean(&runtime, &mut ctx, "=", &[mixed, copy]));
    assert!(boolean(&runtime, &mut ctx, "EQL", &[mixed, copy]));
}

#[test]
fn comparisons_order_infinities_nan_and_extreme_floats_against_exact_values() {
    let (runtime, mut ctx) = setup();
    let one = Word::fixnum(1);
    let infinity = float(&mut ctx, &runtime, f64::INFINITY);
    let negative_infinity = float(&mut ctx, &runtime, f64::NEG_INFINITY);
    let nan = float(&mut ctx, &runtime, f64::NAN);
    let huge = power_of_two(&mut ctx, &runtime, 200);
    let huge_float = float(&mut ctx, &runtime, 2.0_f64.powi(200));
    let negative_huge = float(&mut ctx, &runtime, -(2.0_f64.powi(200)));
    let subnormal = float(&mut ctx, &runtime, f64::from_bits(1));

    for (args, expected) in [
        ([one, infinity], true),
        ([infinity, one], false),
        ([negative_infinity, one], true),
        ([one, negative_infinity], false),
        ([one, nan], false),
        ([negative_huge, one], true),
        ([Word::fixnum(0), subnormal], true),
        ([subnormal, one], true),
    ] {
        assert_eq!(boolean(&runtime, &mut ctx, "<", &args), expected);
    }
    assert!(boolean(&runtime, &mut ctx, "=", &[huge, huge_float]));
    assert!(boolean(&runtime, &mut ctx, "=", &[huge_float, huge]));
}

#[test]
fn complex_equality_and_eql_distinguish_each_component_and_type() {
    let (runtime, mut ctx) = setup();
    let (one, two, three) = (Word::fixnum(1), Word::fixnum(2), Word::fixnum(3));
    let base = complex(&mut ctx, &runtime, one, two);
    let same = complex(&mut ctx, &runtime, one, two);
    let other_imag = complex(&mut ctx, &runtime, one, three);
    let other_real = complex(&mut ctx, &runtime, two, two);
    let real_valued = complex(&mut ctx, &runtime, one, Word::fixnum(0));
    assert!(boolean(&runtime, &mut ctx, "=", &[base, same]));
    assert!(!boolean(&runtime, &mut ctx, "=", &[base, other_imag]));
    assert!(!boolean(&runtime, &mut ctx, "=", &[base, other_real]));
    assert!(boolean(&runtime, &mut ctx, "=", &[one, real_valued]));
    assert!(!boolean(&runtime, &mut ctx, "=", &[two, real_valued]));

    let single = float(&mut ctx, &runtime, 1.0);
    let single_copy = float(&mut ctx, &runtime, 1.0);
    let medium = power_of_two(&mut ctx, &runtime, 70);
    let medium_copy = power_of_two(&mut ctx, &runtime, 70);
    let huge = power_of_two(&mut ctx, &runtime, 200);
    let two_halves = ratio_word(&mut ctx, &runtime, Word::fixnum(4), two);
    let third = ratio_word(&mut ctx, &runtime, one, three);
    for (left, right, expected) in [
        (one, one, true),
        (Word::NIL, Word::NIL, true),
        (single, single_copy, true),
        (medium, medium_copy, true),
        (one, huge, false),
        (huge, one, false),
        (two_halves, third, false),
        (one, single, false),
        (one, Word::NIL, false),
    ] {
        assert_eq!(boolean(&runtime, &mut ctx, "EQL", &[left, right]), expected);
    }
}

#[test]
fn builtins_report_the_offending_argument_and_expected_type() {
    let (runtime, mut ctx) = setup();
    let one = Word::fixnum(1);
    let non_real = complex(&mut ctx, &runtime, one, one);
    let half = float(&mut ctx, &runtime, 0.5);
    for name in ["PLUSP", "MINUSP"] {
        assert_type_error(&runtime, &mut ctx, name, &[non_real], non_real, "REAL");
    }
    for name in ["MIN", "MAX"] {
        let args = [one, non_real];
        assert_type_error(&runtime, &mut ctx, name, &args, non_real, "REAL");
    }
    for name in ["ZEROP", "PLUSP"] {
        assert_type_error(&runtime, &mut ctx, name, &[Word::NIL], Word::NIL, "NUMBER");
    }
    for name in ["+", "<", "=", "MAX"] {
        let args = [one, Word::NIL];
        assert_type_error(&runtime, &mut ctx, name, &args, Word::NIL, "NUMBER");
    }
    for name in ["EVENP", "ODDP"] {
        assert_type_error(&runtime, &mut ctx, name, &[half], half, "INTEGER");
    }
    for name in [
        "NUMBERP",
        "INTEGERP",
        "RATIONALP",
        "FLOATP",
        "REALP",
        "COMPLEXP",
    ] {
        assert!(!boolean(&runtime, &mut ctx, name, &[Word::NIL]), "{name}");
    }
    assert!(matches!(
        call(&runtime, &mut ctx, "FLOAT", &[non_real]),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn malformed_numeric_objects_are_not_numbers() {
    let (runtime, mut ctx) = setup();
    let (zero, one) = (Word::fixnum(0), Word::fixnum(1));
    let malformed = [
        ratio_word(&mut ctx, &runtime, one, zero),
        ratio_word(&mut ctx, &runtime, Word::NIL, one),
        ratio_word(&mut ctx, &runtime, one, Word::NIL),
        complex(&mut ctx, &runtime, Word::NIL, one),
        complex(&mut ctx, &runtime, one, Word::NIL),
    ];
    for value in malformed {
        assert!(!boolean(&runtime, &mut ctx, "NUMBERP", &[value]));
    }
    assert!(matches!(
        call(&runtime, &mut ctx, "FLOAT", &[Word::NIL]),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn a_complex_zero_divisor_fails_like_an_exact_zero_divisor() {
    let (runtime, mut ctx) = setup();
    let (zero, one) = (Word::fixnum(0), Word::fixnum(1));
    let complex_zero = complex(&mut ctx, &runtime, zero, zero);
    let exact = call(&runtime, &mut ctx, "/", &[one, zero]).unwrap_err();
    ctx.take_pending_condition();
    let complex = call(&runtime, &mut ctx, "/", &[one, complex_zero]).unwrap_err();
    assert_eq!(
        core::mem::discriminant(&complex),
        core::mem::discriminant(&exact)
    );
}
