#![expect(
    clippy::unwrap_used,
    reason = "tests assert numeric results and conditions"
)]
//! `EXP`, `EXPT` and the functions whose real arguments have complex results.

use ncl_conditions::ConditionIdentifier;
use ncl_object::{
    DoubleFloat, FunctionObject, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object, complex_imag, complex_real, double_value, make_complex, make_double,
    make_ratio,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn try_call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function =
        FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    try_call(runtime, ctx, name, args).unwrap()
}

fn assert_condition(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
    expected: ConditionIdentifier,
) {
    assert_eq!(
        try_call(runtime, ctx, name, args),
        Err(ObjectError::TypeError),
        "{name}"
    );
    let condition = ctx.take_pending_condition().unwrap();
    let class = ncl_conditions::condition_class_of(ctx, condition).unwrap();
    let expected = expected.class(ctx, runtime).unwrap();
    assert_eq!(class.as_word(), expected.as_word(), "{name}");
}

fn float(ctx: &mut ThreadContext, runtime: &Runtime, value: f64) -> Word {
    make_double(ctx, runtime, value).unwrap().into()
}

fn complex(ctx: &mut ThreadContext, runtime: &Runtime, real: f64, imag: f64) -> Word {
    let real = float(ctx, runtime, real);
    let imag = float(ctx, runtime, imag);
    make_complex(ctx, runtime, real, imag).unwrap().into()
}

fn double(ctx: &ThreadContext, value: Word) -> f64 {
    let ObjectRef::DoubleFloat(value) = classify_object(ctx, value) else {
        panic!("expected a double, got {:?}", classify_object(ctx, value))
    };
    double_value(ctx, DoubleFloat::from_word(value)).unwrap()
}

fn parts(ctx: &ThreadContext, value: Word) -> (f64, f64) {
    let ObjectRef::Complex(value) = classify_object(ctx, value) else {
        panic!("expected a complex, got {:?}", classify_object(ctx, value))
    };
    let value = ncl_object::Complex::from_word(value);
    (
        double(ctx, complex_real(ctx, value).unwrap()),
        double(ctx, complex_imag(ctx, value).unwrap()),
    )
}

fn assert_close(actual: (f64, f64), expected: (f64, f64)) {
    let near = |left: f64, right: f64| (left - right).abs() < 1e-12;
    assert!(
        near(actual.0, expected.0) && near(actual.1, expected.1),
        "{actual:?} is not {expected:?}"
    );
}

#[test]
fn finite_operands_with_an_infinite_result_signal_overflow() {
    let (runtime, mut ctx) = setup();
    let large = float(&mut ctx, &runtime, 1000.0);
    let largest = float(&mut ctx, &runtime, f64::MAX);
    let negative = float(&mut ctx, &runtime, -f64::MAX);
    let wide = complex(&mut ctx, &runtime, 1000.0, 1.0);
    let base = complex(&mut ctx, &runtime, f64::MAX, 1.0);
    let overflow = ConditionIdentifier::FloatingPointOverflow;
    for argument in [large, wide, Word::fixnum(1000)] {
        assert_condition(&runtime, &mut ctx, "EXP", &[argument], overflow);
    }
    let diagonal = complex(&mut ctx, &runtime, f64::MAX, f64::MAX);
    for base in [largest, negative, base, diagonal] {
        let args = [base, Word::fixnum(3)];
        assert_condition(&runtime, &mut ctx, "EXPT", &args, overflow);
    }
    let args = [Word::fixnum(-10), Word::fixnum(401)];
    let wide = call(&runtime, &mut ctx, "EXPT", &args);
    let half = float(&mut ctx, &runtime, 0.5);
    assert_condition(&runtime, &mut ctx, "EXPT", &[wide, half], overflow);
}

#[test]
fn infinite_operands_keep_their_infinite_result() {
    let (runtime, mut ctx) = setup();
    let infinity = float(&mut ctx, &runtime, f64::INFINITY);
    let power = call(&runtime, &mut ctx, "EXPT", &[infinity, Word::fixnum(2)]);
    assert!(double(&ctx, power).is_infinite());
    let mixed = complex(&mut ctx, &runtime, f64::INFINITY, 1.0);
    let result = call(&runtime, &mut ctx, "EXP", &[mixed]);
    assert!(parts(&ctx, result).0.is_infinite());
}

#[test]
fn an_overflow_condition_needs_its_class_and_heap_space() {
    let (runtime, mut ctx) = setup();
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .unwrap();
    let result = try_call(&runtime, &mut ctx, "EXP", &[Word::fixnum(1000)]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    assert!(matches!(result, Err(ObjectError::Storage(_))), "{result:?}");

    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let result = try_call(&runtime, &mut ctx, "EXP", &[Word::fixnum(1000)]);
    assert_eq!(result, Err(ObjectError::Layout));
}

#[test]
fn a_real_base_with_an_integral_exponent_has_a_real_power() {
    let (runtime, mut ctx) = setup();
    let odd_bignum = {
        let args = [Word::fixnum(2), Word::fixnum(130)];
        let power = call(&runtime, &mut ctx, "EXPT", &args);
        call(&runtime, &mut ctx, "+", &[power, Word::fixnum(1)])
    };
    let three = float(&mut ctx, &runtime, 3.0);
    let zero = float(&mut ctx, &runtime, 0.0);
    for (base, exponent, expected) in [
        (2.0, Word::fixnum(3), 8.0),
        (-2.0, Word::fixnum(3), -8.0),
        (-2.0, Word::fixnum(2), 4.0),
        (-2.0, Word::fixnum(-1), -0.5),
        (-2.0, three, -8.0),
        (-2.0, zero, 1.0),
        (0.0, Word::fixnum(0), 1.0),
        (0.0, Word::fixnum(2), 0.0),
        (-0.0, Word::fixnum(3), -0.0),
    ] {
        let base_word = float(&mut ctx, &runtime, base);
        let power = call(&runtime, &mut ctx, "EXPT", &[base_word, exponent]);
        assert_eq!(
            double(&ctx, power).to_bits(),
            f64::to_bits(expected),
            "{base}"
        );
    }
    let minus_one = float(&mut ctx, &runtime, -1.0);
    if let Ok(power) = try_call(&runtime, &mut ctx, "EXPT", &[minus_one, odd_bignum]) {
        assert_eq!(double(&ctx, power).to_bits(), (-1.0_f64).to_bits());
    } else {
        panic!("a float base accepts a bignum exponent")
    }
    let nan = float(&mut ctx, &runtime, f64::NAN);
    let power = call(&runtime, &mut ctx, "EXPT", &[nan, Word::fixnum(2)]);
    assert!(double(&ctx, power).is_nan());
}

#[test]
fn a_non_negative_base_with_a_fractional_exponent_has_a_real_power() {
    let (runtime, mut ctx) = setup();
    let half = float(&mut ctx, &runtime, 0.5);
    for (base, expected) in [(0.0, 0.0), (4.0, 2.0), (f64::INFINITY, f64::INFINITY)] {
        let base = float(&mut ctx, &runtime, base);
        let power = call(&runtime, &mut ctx, "EXPT", &[base, half]);
        assert_eq!(double(&ctx, power).to_bits(), f64::to_bits(expected));
    }
}

#[test]
fn a_negative_base_with_a_fractional_exponent_has_the_principal_root() {
    let (runtime, mut ctx) = setup();
    let third: Word = make_ratio(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(3))
        .unwrap()
        .into();
    let root = call(&runtime, &mut ctx, "EXPT", &[Word::fixnum(-8), third]);
    assert_close(parts(&ctx, root), (1.0, 3.0_f64.sqrt()));
}

#[test]
fn complex_operands_follow_the_exponential_definition() {
    let (runtime, mut ctx) = setup();
    let base = complex(&mut ctx, &runtime, 0.0, 2.0);
    let square = call(&runtime, &mut ctx, "EXPT", &[base, Word::fixnum(2)]);
    assert_close(parts(&ctx, square), (-4.0, 0.0));
    let zero = complex(&mut ctx, &runtime, 0.0, 0.0);
    for base in [base, zero] {
        let one = call(&runtime, &mut ctx, "EXPT", &[base, Word::fixnum(0)]);
        assert_eq!(parts(&ctx, one), (1.0, 0.0));
    }
    let one = float(&mut ctx, &runtime, 1.0);
    let exponential = call(&runtime, &mut ctx, "EXP", &[one]);
    assert_eq!(double(&ctx, exponential).to_bits(), 1.0_f64.exp().to_bits());
}

#[test]
fn a_zero_base_follows_the_sign_of_the_exponent() {
    let (runtime, mut ctx) = setup();
    let zero = float(&mut ctx, &runtime, 0.0);
    let complex_zero = complex(&mut ctx, &runtime, 0.0, 0.0);
    let two = float(&mut ctx, &runtime, 2.0);
    let ratio: Word = make_ratio(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
        .unwrap()
        .into();
    let exact: Word = make_complex(&mut ctx, &runtime, Word::fixnum(2), Word::fixnum(2))
        .unwrap()
        .into();
    let inexact = complex(&mut ctx, &runtime, 2.0, 0.5);
    for base in [Word::fixnum(0), zero, complex_zero] {
        for exponent in [Word::fixnum(2), two, ratio, exact, inexact] {
            let power = call(&runtime, &mut ctx, "EXPT", &[base, exponent]);
            let product = call(&runtime, &mut ctx, "*", &[base, exponent]);
            assert_eq!(
                call(&runtime, &mut ctx, "EQL", &[power, product]),
                Word::TRUE
            );
        }
        assert_condition(
            &runtime,
            &mut ctx,
            "EXPT",
            &[base, Word::fixnum(-1)],
            ConditionIdentifier::DivisionByZero,
        );
    }
}

#[test]
fn signum_of_a_float_zero_is_the_argument() {
    let (runtime, mut ctx) = setup();
    for (value, expected) in [(0.0, 0.0), (-0.0, -0.0), (13122.0, 1.0), (-0.5, -1.0)] {
        let input = float(&mut ctx, &runtime, value);
        let sign = call(&runtime, &mut ctx, "SIGNUM", &[input]);
        assert_eq!(double(&ctx, sign).to_bits(), f64::to_bits(expected));
    }
}

#[test]
fn real_arguments_outside_the_real_domain_have_complex_results() {
    let (runtime, mut ctx) = setup();
    let half_pi = std::f64::consts::FRAC_PI_2;
    let half_log_three = 3.0_f64.ln() / 2.0;
    for (name, value, expected) in [
        ("ACOSH", 0, (0.0, half_pi)),
        ("ACOSH", -2, (2.0_f64.acosh(), 2.0 * half_pi)),
        ("ATANH", 2, (half_log_three, -half_pi)),
        ("ATANH", -2, (-half_log_three, half_pi)),
    ] {
        let result = call(&runtime, &mut ctx, name, &[Word::fixnum(value)]);
        assert_close(parts(&ctx, result), expected);
    }
    let infinity = float(&mut ctx, &runtime, f64::INFINITY);
    let limit = call(&runtime, &mut ctx, "ATANH", &[infinity]);
    assert_close(parts(&ctx, limit), (0.0, -half_pi));
    let half = float(&mut ctx, &runtime, 0.5);
    let inside = call(&runtime, &mut ctx, "ATANH", &[half]);
    assert_close((double(&ctx, inside), 0.0), (0.5_f64.atanh(), 0.0));
    let outside = call(&runtime, &mut ctx, "ACOSH", &[Word::fixnum(2)]);
    assert_close((double(&ctx, outside), 0.0), (2.0_f64.acosh(), 0.0));
}
