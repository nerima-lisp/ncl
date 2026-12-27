#![expect(clippy::unwrap_used, reason = "tests assert exact complex results")]
//! Complex numbers with rational parts stay exact through arithmetic.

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

/// A rational given as a numerator and a denominator.
type Rational = (i64, i64);

fn rational(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    (numerator, denominator): Rational,
) -> Word {
    if denominator == 1 {
        return Word::fixnum(numerator);
    }
    let (numerator, denominator) = (Word::fixnum(numerator), Word::fixnum(denominator));
    make_ratio(ctx, runtime, numerator, denominator)
        .unwrap()
        .into()
}

/// An exact number; a zero imaginary part gives a real number.
fn exact(runtime: &Runtime, ctx: &mut ThreadContext, real: Rational, imag: Rational) -> Word {
    let real = rational(runtime, ctx, real);
    if imag.0 == 0 {
        return real;
    }
    let imag = rational(runtime, ctx, imag);
    make_complex(ctx, runtime, real, imag).unwrap().into()
}

fn eql(runtime: &Runtime, ctx: &mut ThreadContext, left: Word, right: Word) -> bool {
    call(runtime, ctx, "EQL", &[left, right]) == Word::TRUE
}

fn double(ctx: &ThreadContext, value: Word) -> f64 {
    assert!(matches!(
        classify_object(ctx, value),
        ObjectRef::DoubleFloat(_)
    ));
    double_value(ctx, DoubleFloat::from_word(value)).unwrap()
}

fn double_parts(ctx: &ThreadContext, value: Word) -> (f64, f64) {
    let ObjectRef::Complex(value) = classify_object(ctx, value) else {
        panic!("expected a complex number")
    };
    let value = ncl_object::Complex::from_word(value);
    (
        double(ctx, complex_real(ctx, value).unwrap()),
        double(ctx, complex_imag(ctx, value).unwrap()),
    )
}

#[test]
fn arithmetic_on_rational_parts_is_exact() {
    let (runtime, mut ctx) = setup();
    let i = |value| (value, 1);
    for (name, left, right, expected) in [
        ("+", (i(1), i(2)), (i(3), i(4)), (i(4), i(6))),
        ("+", (i(1), i(2)), (i(3), i(-2)), (i(4), i(0))),
        ("+", (i(1), i(2)), ((1, 2), i(0)), ((3, 2), i(2))),
        ("-", (i(1), i(2)), (i(3), i(5)), (i(-2), i(-3))),
        ("-", (i(1), i(0)), (i(3), i(5)), (i(-2), i(-5))),
        ("*", (i(1), i(2)), (i(3), i(4)), (i(-5), i(10))),
        ("*", (i(1), i(2)), (i(1), i(-2)), (i(5), i(0))),
        ("*", (i(0), i(0)), (i(2), i(2)), (i(0), i(0))),
        ("/", (i(1), i(2)), (i(3), i(4)), ((11, 25), (2, 25))),
        ("/", (i(1), i(0)), (i(0), i(2)), (i(0), (-1, 2))),
        ("/", (i(1), i(2)), (i(2), i(0)), ((1, 2), i(1))),
    ] {
        let left_word = exact(&runtime, &mut ctx, left.0, left.1);
        let right_word = exact(&runtime, &mut ctx, right.0, right.1);
        let expected_word = exact(&runtime, &mut ctx, expected.0, expected.1);
        let actual = call(&runtime, &mut ctx, name, &[left_word, right_word]);
        assert!(
            eql(&runtime, &mut ctx, actual, expected_word),
            "{name} {left:?} {right:?}"
        );
    }
}

#[test]
fn unary_operations_keep_rational_parts() {
    let (runtime, mut ctx) = setup();
    let value = exact(&runtime, &mut ctx, (1, 2), (3, 1));
    for (name, real, imag) in [
        ("-", (-1, 2), (-3, 1)),
        ("/", (2, 37), (-12, 37)),
        ("1+", (3, 2), (3, 1)),
        ("1-", (-1, 2), (3, 1)),
        ("CONJUGATE", (1, 2), (-3, 1)),
    ] {
        let expected = exact(&runtime, &mut ctx, real, imag);
        let actual = call(&runtime, &mut ctx, name, &[value]);
        assert!(eql(&runtime, &mut ctx, actual, expected), "{name}");
    }
    let ratio = exact(&runtime, &mut ctx, (1, 2), (0, 1));
    let conjugate = call(&runtime, &mut ctx, "CONJUGATE", &[ratio]);
    assert!(eql(&runtime, &mut ctx, conjugate, ratio));
}

#[test]
fn integer_powers_of_exact_complex_numbers_are_exact() {
    let (runtime, mut ctx) = setup();
    for (base, exponent, expected) in [
        (((0, 1), (2, 1)), 2, ((-4, 1), (0, 1))),
        (((1, 1), (1, 1)), 2, ((0, 1), (2, 1))),
        (((1, 2), (1, 3)), 3, ((-1, 24), (23, 108))),
        (((1, 1), (1, 1)), -2, ((0, 1), (-1, 2))),
        (((1, 2), (1, 3)), 1, ((1, 2), (1, 3))),
        (((-7, 1), (-7, 1)), 0, ((1, 1), (0, 1))),
    ] {
        let base_word = exact(&runtime, &mut ctx, base.0, base.1);
        let expected_word = exact(&runtime, &mut ctx, expected.0, expected.1);
        let args = [base_word, Word::fixnum(exponent)];
        let actual = call(&runtime, &mut ctx, "EXPT", &args);
        assert!(
            eql(&runtime, &mut ctx, actual, expected_word),
            "{base:?} ^ {exponent}"
        );
    }
}

#[test]
fn a_float_operand_makes_the_result_a_float_complex() {
    let (runtime, mut ctx) = setup();
    let value = exact(&runtime, &mut ctx, (1, 1), (2, 1));
    let half: Word = make_double(&mut ctx, &runtime, 0.5).unwrap().into();
    for (name, expected) in [
        ("+", (1.5, 2.0)),
        ("-", (0.5, 2.0)),
        ("*", (0.5, 1.0)),
        ("/", (2.0, 4.0)),
    ] {
        let actual = call(&runtime, &mut ctx, name, &[value, half]);
        assert_eq!(double_parts(&ctx, actual), expected, "{name}");
    }
    let mixed: Word = make_complex(&mut ctx, &runtime, Word::fixnum(1), half)
        .unwrap()
        .into();
    let sum = call(&runtime, &mut ctx, "+", &[mixed, value]);
    assert_eq!(double_parts(&ctx, sum), (2.0, 2.5));
}

#[test]
fn magnitude_direction_and_phase_are_floats() {
    let (runtime, mut ctx) = setup();
    let value = exact(&runtime, &mut ctx, (3, 1), (4, 1));
    let magnitude = call(&runtime, &mut ctx, "ABS", &[value]);
    assert_eq!(double(&ctx, magnitude).to_bits(), 5.0_f64.to_bits());
    let direction = call(&runtime, &mut ctx, "SIGNUM", &[value]);
    assert_eq!(double_parts(&ctx, direction), (0.6, 0.8));
    let phase = call(&runtime, &mut ctx, "PHASE", &[value]);
    assert_eq!(double(&ctx, phase).to_bits(), 4.0_f64.atan2(3.0).to_bits());
}

#[test]
fn predicates_and_equality_read_exact_parts() {
    let (runtime, mut ctx) = setup();
    let value = exact(&runtime, &mut ctx, (1, 1), (2, 1));
    let other = exact(&runtime, &mut ctx, (1, 1), (3, 1));
    let floats: Word = {
        let real = make_double(&mut ctx, &runtime, 1.0).unwrap().into();
        let imag = make_double(&mut ctx, &runtime, 2.0).unwrap().into();
        make_complex(&mut ctx, &runtime, real, imag).unwrap().into()
    };
    for (name, args, expected) in [
        ("COMPLEXP", vec![value], true),
        ("REALP", vec![value], false),
        ("ZEROP", vec![value], false),
        ("=", vec![value, floats], true),
        ("=", vec![value, other], false),
        ("EQL", vec![value, floats], false),
        ("EQL", vec![value, other], false),
    ] {
        let actual = call(&runtime, &mut ctx, name, &args) == Word::TRUE;
        assert_eq!(actual, expected, "{name}");
    }
    let zero: Word = make_complex(&mut ctx, &runtime, Word::fixnum(0), Word::fixnum(0))
        .unwrap()
        .into();
    assert_eq!(call(&runtime, &mut ctx, "ZEROP", &[zero]), Word::TRUE);
    assert_eq!(
        try_call(&runtime, &mut ctx, "FLOOR", &[value]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn wide_parts_survive_collection() {
    let (runtime, mut ctx) = setup();
    let args = [Word::fixnum(2), Word::fixnum(200)];
    let mut wide = call(&runtime, &mut ctx, "EXPT", &args);
    let wide_root = ncl_object::push_root(&mut ctx, &mut wide);
    let mut value: Word = make_complex(&mut ctx, &runtime, wide, wide).unwrap().into();
    let value_root = ncl_object::push_root(&mut ctx, &mut value);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut sum = call(&runtime, &mut ctx, "+", &[value, value]);
    let sum_root = ncl_object::push_root(&mut ctx, &mut sum);
    let mut half = call(&runtime, &mut ctx, "/", &[sum, Word::fixnum(2)]);
    let half_root = ncl_object::push_root(&mut ctx, &mut half);
    assert!(eql(&runtime, &mut ctx, half, value));
    assert!(ncl_object::pop_root(&mut ctx, half_root));
    assert!(ncl_object::pop_root(&mut ctx, sum_root));
    assert!(ncl_object::pop_root(&mut ctx, value_root));
    assert!(ncl_object::pop_root(&mut ctx, wide_root));
}

#[test]
fn unary_minus_flips_the_sign_of_every_part() {
    let (runtime, mut ctx) = setup();

    for value in [0.0, -0.0, 1.5, f64::INFINITY] {
        let argument = make_double(&mut ctx, &runtime, value).unwrap().into();
        let negated = call(&runtime, &mut ctx, "-", &[argument]);
        assert_eq!(double(&ctx, negated).to_bits(), (-value).to_bits());
    }

    for (real, imag) in [(0.0, 0.0), (1.0, -0.0), (-2.5, 4.0)] {
        let real_word = make_double(&mut ctx, &runtime, real).unwrap();
        let imag_word = make_double(&mut ctx, &runtime, imag).unwrap();
        let argument = make_complex(&mut ctx, &runtime, real_word.into(), imag_word.into())
            .unwrap()
            .into();
        let negated = call(&runtime, &mut ctx, "-", &[argument]);
        let (negated_real, negated_imag) = double_parts(&ctx, negated);
        assert_eq!(negated_real.to_bits(), (-real).to_bits());
        assert_eq!(negated_imag.to_bits(), (-imag).to_bits());
    }

    for (real, imag) in [((2, 3), (0, 1)), ((0, 1), (-1, 2)), ((3, 1), (4, 1))] {
        let argument = exact(&runtime, &mut ctx, real, imag);
        let negated = call(&runtime, &mut ctx, "-", &[argument]);
        let expected = exact(&runtime, &mut ctx, (-real.0, real.1), (-imag.0, imag.1));
        assert!(eql(&runtime, &mut ctx, negated, expected));
    }
}
