use super::*;
use ncl_object::make_bignum_from_i128;

#[expect(
    clippy::expect_used,
    reason = "fixture failures should fail their test directly without propagating Result branches"
)]
fn test_value<T>(result: Result<T, ObjectError>) -> T {
    result.expect("arithmetic test fixture operation should succeed")
}

fn context() -> (Runtime, ThreadContext) {
    let runtime = test_value(Runtime::new());
    let mut ctx = ThreadContext::new();
    test_value(ctx.register(&runtime));
    test_value(super::super::register(&runtime, &mut ctx));
    (runtime, ctx)
}

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    let function = test_value(
        runtime
            .function(ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::TypeError),
    );
    let function = test_value(ncl_object::FunctionObject::try_from(function));
    test_value(runtime.call_builtin(ctx, function, args))
}

fn bignum(ctx: &mut ThreadContext, runtime: &Runtime, value: i128) -> Word {
    test_value(make_bignum_from_i128(ctx, runtime, value)).into()
}

fn assert_integer_number(actual: Number, expected: &Integer) {
    let actual = match actual {
        Number::Integer(value) => Integer::from_i128(value),
        Number::BigInteger(value) => value,
        other => panic!("expected integer result, got {other:?}"),
    };
    assert_eq!(&actual, expected);
}

#[test]
fn arithmetic_preserves_fixnum_bignum_boundary_and_argument_order() {
    let (runtime, mut ctx) = context();
    let max = i128::from(crate::MOST_POSITIVE_FIXNUM);
    let fixnum = Word::fixnum(crate::MOST_POSITIVE_FIXNUM);
    let next = bignum(&mut ctx, &runtime, max + 1);

    let result = test_value(add(&mut ctx, &runtime, &[fixnum, Word::fixnum(1)]));
    assert_eq!(test_value(integer(&ctx, result)), max + 1);
    let result = test_value(sub(&mut ctx, &runtime, &[next, Word::fixnum(1)]));
    assert_eq!(test_value(integer(&ctx, result)), max);
    let result = test_value(mul(
        &mut ctx,
        &runtime,
        &[Word::fixnum(2), Word::fixnum(3), Word::fixnum(4)],
    ));
    assert_eq!(test_value(integer(&ctx, result)), 24);
    let result = test_value(sub(
        &mut ctx,
        &runtime,
        &[Word::fixnum(10), Word::fixnum(2), Word::fixnum(3)],
    ));
    assert_eq!(test_value(integer(&ctx, result)), 5);
    let result = test_value(one_plus(&mut ctx, &runtime, &[fixnum]));
    assert_eq!(test_value(integer(&ctx, result)), max + 1);
    let result = test_value(one_minus(&mut ctx, &runtime, &[next]));
    assert_eq!(test_value(integer(&ctx, result)), max);

    assert_integer_number(
        test_value(add_pair(Number::Integer(40), Number::Integer(2))),
        &Integer::from_i128(42),
    );
}

#[test]
fn arithmetic_promotes_i64_and_i128_boundary_results_without_wrapping() {
    let (runtime, mut ctx) = context();
    let min_i64 = bignum(&mut ctx, &runtime, i128::from(i64::MIN));
    assert_eq!(test_value(integer(&ctx, min_i64)), i128::from(i64::MIN));
    let min_i64_minus_one = test_value(sub(&mut ctx, &runtime, &[min_i64, Word::fixnum(1)]));
    assert_eq!(
        test_value(integer(&ctx, min_i64_minus_one)),
        i128::from(i64::MIN) - 1
    );

    let max = bignum(&mut ctx, &runtime, i128::MAX);
    let min = bignum(&mut ctx, &runtime, i128::MIN);
    assert_eq!(test_value(integer(&ctx, max)), i128::MAX);
    assert_eq!(test_value(integer(&ctx, min)), i128::MIN);

    let two_to_127 = Integer::from_limbs(false, &[0, 0, 0, 0x8000_0000]);
    let negative_two_to_127_minus_one = Integer::from_limbs(true, &[1, 0, 0, 0x8000_0000]);
    let twice_i128_max =
        Integer::from_limbs(false, &[0xffff_fffe, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff]);
    assert!(two_to_127.to_i128().is_none());
    assert!(negative_two_to_127_minus_one.to_i128().is_none());
    assert!(twice_i128_max.to_i128().is_none());
    assert_integer_number(
        test_value(add_pair(Number::Integer(i128::MAX), Number::Integer(1))),
        &two_to_127,
    );
    assert_integer_number(
        test_value(sub_pair(Number::Integer(i128::MIN), Number::Integer(1))),
        &negative_two_to_127_minus_one,
    );
    assert_integer_number(
        test_value(mul_pair(Number::Integer(i128::MAX), Number::Integer(2))),
        &twice_i128_max,
    );
    assert_integer_number(
        test_value(div_pair(Number::Integer(i128::MIN), Number::Integer(-1))),
        &two_to_127,
    );

}

#[test]
fn arithmetic_promotes_i128_overflow_and_abs_minimum() {
    let (runtime, mut ctx) = context();
    let max = bignum(&mut ctx, &runtime, i128::MAX);
    let one = Word::fixnum(1);
    let near_min = bignum(&mut ctx, &runtime, i128::MIN + 1);
    let min = bignum(&mut ctx, &runtime, i128::MIN);
    let two_to_127 = Integer::from_limbs(false, &[0, 0, 0, 0x8000_0000]);
    let negative_two_to_127_minus_one = Integer::from_limbs(true, &[1, 0, 0, 0x8000_0000]);
    let twice_i128_max =
        Integer::from_limbs(false, &[0xffff_fffe, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff]);

    let result = test_value(add(&mut ctx, &runtime, &[max, one]));
    assert_eq!(test_value(arbitrary_integer(&ctx, result)), two_to_127);
    let result = test_value(sub(&mut ctx, &runtime, &[near_min, one]));
    assert_eq!(test_value(integer(&ctx, result)), i128::MIN);
    let below_min = test_value(sub(&mut ctx, &runtime, &[min, one]));
    assert_eq!(
        test_value(arbitrary_integer(&ctx, below_min)),
        negative_two_to_127_minus_one
    );
    let result = test_value(mul(&mut ctx, &runtime, &[max, Word::fixnum(2)]));
    assert_eq!(test_value(arbitrary_integer(&ctx, result)), twice_i128_max);
    assert_integer_number(
        test_value(abs_number(Number::Integer(i128::MIN))),
        &two_to_127,
    );
}

#[test]
fn comparisons_keep_pairwise_and_chain_semantics_at_boundary() {
    let (runtime, mut ctx) = context();
    let max = i128::from(crate::MOST_POSITIVE_FIXNUM);
    let fixnum = Word::fixnum(crate::MOST_POSITIVE_FIXNUM);
    let next = bignum(&mut ctx, &runtime, max + 1);
    let after = bignum(&mut ctx, &runtime, max + 2);

    assert_eq!(
        test_value(equal(&ctx, &runtime, &[fixnum, next])),
        Word::NIL
    );
    assert_eq!(
        test_value(not_equal(&ctx, &runtime, &[fixnum, next, after])),
        Word::TRUE
    );
    assert_eq!(
        test_value(less(&mut ctx, &runtime, &[fixnum, next, after])),
        Word::TRUE
    );
    assert_eq!(
        test_value(greater(&mut ctx, &runtime, &[after, next, fixnum])),
        Word::TRUE
    );
    assert_eq!(
        test_value(less_equal(&mut ctx, &runtime, &[fixnum, next, next])),
        Word::TRUE
    );
    assert_eq!(
        test_value(greater_equal(&mut ctx, &runtime, &[after, next, next])),
        Word::TRUE
    );
}

#[test]
fn registered_arithmetic_and_comparisons_use_builtin_boundary() {
    let (runtime, mut ctx) = context();
    let max = i128::from(crate::MOST_POSITIVE_FIXNUM);
    let fixnum = Word::fixnum(crate::MOST_POSITIVE_FIXNUM);
    let next = bignum(&mut ctx, &runtime, max + 1);

    let addition = call(&runtime, &mut ctx, "+", &[fixnum, Word::fixnum(1)]);
    assert_eq!(test_value(integer(&ctx, addition)), max + 1);
    let result = call(&runtime, &mut ctx, "-", &[next, Word::fixnum(1)]);
    assert_eq!(test_value(integer(&ctx, result)), max);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "*",
            &[Word::fixnum(2), Word::fixnum(3), Word::fixnum(4)],
        ),
        Word::fixnum(24)
    );
    let result = call(&runtime, &mut ctx, "1+", &[fixnum]);
    assert_eq!(test_value(integer(&ctx, result)), max + 1);
    let result = call(&runtime, &mut ctx, "1-", &[next]);
    assert_eq!(test_value(integer(&ctx, result)), max);
    assert_eq!(call(&runtime, &mut ctx, "=", &[fixnum, next]), Word::NIL);
    assert_eq!(call(&runtime, &mut ctx, "/=", &[fixnum, next]), Word::TRUE);
    assert_eq!(call(&runtime, &mut ctx, "<", &[fixnum, next]), Word::TRUE);
    assert_eq!(call(&runtime, &mut ctx, ">", &[next, fixnum]), Word::TRUE);
    assert_eq!(call(&runtime, &mut ctx, "<=", &[fixnum, next]), Word::TRUE);
    assert_eq!(call(&runtime, &mut ctx, ">=", &[next, fixnum]), Word::TRUE);
}

fn fastest(mut run: impl FnMut()) -> std::time::Duration {
    (0..3)
        .map(|_| {
            let start = std::time::Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

// The bounds are relative to a limb-level reference in the same process, so host load cancels out.
#[test]
fn integer_add_sub_mul_stay_on_the_limb_path() {
    let big = test_value(
        Integer::from_i128(1)
            .ash(1 << 18)
            .ok_or(ObjectError::TypeError),
    );
    let three = Integer::from_i128(3);
    let reference = fastest(|| {
        std::hint::black_box(big.clone().add(&big));
        std::hint::black_box(big.clone().sub(&three));
        std::hint::black_box(big.clone().mul(&three));
    });
    let measured = fastest(|| {
        let number = || Number::BigInteger(big.clone());
        std::hint::black_box(test_value(add_pair(number(), number())));
        std::hint::black_box(test_value(sub_pair(number(), Number::Integer(3))));
        std::hint::black_box(test_value(mul_pair(number(), Number::Integer(3))));
    });
    assert!(measured < reference * 20, "{measured:?} vs {reference:?}");
}

#[test]
fn ratio_power_raises_coprime_parts_without_reducing() {
    const EXPONENT: i128 = 6000;
    let repeated = |factor: i128| {
        (0..EXPONENT).fold(Integer::from_i128(1), |product, _| {
            test_value(
                product
                    .mul(&Integer::from_i128(factor))
                    .ok_or(ObjectError::TypeError),
            )
        })
    };
    let reference = fastest(|| {
        std::hint::black_box((repeated(3), repeated(2)));
    });
    let base = Number::Ratio(Integer::from_i128(3), Integer::from_i128(2));
    let mut result = None;
    let measured = fastest(|| {
        result = core::checked_integer_power(&base, EXPONENT);
    });
    assert!(
        matches!(&result, Some(Number::Ratio(n, d)) if *n == repeated(3) && *d == repeated(2)),
        "{result:?}"
    );
    assert!(measured < reference * 20, "{measured:?} vs {reference:?}");

    let negative = Number::Ratio(Integer::from_i128(-3), Integer::from_i128(2));
    let inverted = core::checked_integer_power(&negative, -3);
    assert!(
        matches!(&inverted, Some(Number::Ratio(n, d))
            if *n == Integer::from_i128(-8) && *d == Integer::from_i128(27)),
        "{inverted:?}"
    );
}

fn try_call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = test_value(
        runtime
            .function(ctx, "COMMON-LISP", name)
            .ok_or(ObjectError::UndefinedFunction),
    );
    let function = test_value(ncl_object::FunctionObject::try_from(function));
    runtime.call_builtin(ctx, function, args)
}

fn complex(ctx: &mut ThreadContext, runtime: &Runtime, real: f64, imag: f64) -> Word {
    test_value(word(ctx, runtime, Number::Complex(real, imag)))
}

#[test]
fn numeric_operators_reject_arguments_outside_their_domain() {
    let (runtime, mut ctx) = context();
    let float = test_value(word(&mut ctx, &runtime, Number::Float(1.5)));
    for name in [
        "+", "-", "*", "/", "=", "/=", "<", ">", "<=", ">=", "MAX", "MIN", "1+", "1-", "ABS",
        "SIGNUM", "ZEROP", "PLUSP", "MINUSP",
    ] {
        test_value(try_call(&runtime, &mut ctx, name, &[Word::fixnum(1)]));
        let result = try_call(&runtime, &mut ctx, name, &[Word::TRUE]);
        assert_eq!(result, Err(ObjectError::TypeError), "{name}");
    }
    for name in ["EVENP", "ODDP"] {
        test_value(try_call(&runtime, &mut ctx, name, &[Word::fixnum(1)]));
        let result = try_call(&runtime, &mut ctx, name, &[float]);
        assert_eq!(result, Err(ObjectError::TypeError), "{name}");
    }
    let non_real = complex(&mut ctx, &runtime, 1.0, 1.0);
    for name in ["PLUSP", "MINUSP", "<", "MAX", "MIN"] {
        let result = try_call(&runtime, &mut ctx, name, &[non_real]);
        assert_eq!(result, Err(ObjectError::TypeError), "{name}");
    }
    assert!(matches!(
        real_number(&ctx, Word::fixnum(1)),
        Ok(Number::Integer(1))
    ));
    assert!(matches!(
        real_number(&ctx, Word::TRUE),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        real_number(&ctx, non_real),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn predicates_and_comparisons_reject_missing_or_non_numeric_arguments() {
    let (runtime, mut ctx) = context();
    let none: &[Word] = &[];
    let one: &[Word] = &[Word::fixnum(1)];
    for predicate in [numberp, integerp, rationalp, floatp, realp, complexp] {
        test_value(predicate(&ctx, &runtime, one));
        assert_eq!(predicate(&ctx, &runtime, none), Err(ObjectError::TypeError));
    }
    for predicate in [zerop, plusp, minusp, evenp, oddp, max, min] {
        test_value(predicate(&mut ctx, &runtime, one));
        assert_eq!(
            predicate(&mut ctx, &runtime, none),
            Err(ObjectError::TypeError)
        );
    }
    for identity in [eq, eql] {
        assert_eq!(identity(&ctx, &runtime, none), Err(ObjectError::TypeError));
    }
    let non_number = &[Word::TRUE];
    for comparison in [equal, not_equal] {
        assert_eq!(
            comparison(&ctx, &runtime, non_number),
            Err(ObjectError::TypeError)
        );
    }
    for comparison in [less, max, min] {
        assert_eq!(
            comparison(&mut ctx, &runtime, non_number),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn eql_compares_the_normalized_values_of_ratio_objects() {
    let (runtime, mut ctx) = context();
    let mut ratio_object = |numerator, denominator| -> Word {
        test_value(ncl_object::make_ratio(
            &mut ctx,
            &runtime,
            Word::fixnum(numerator),
            Word::fixnum(denominator),
        ))
        .into()
    };
    let integral = ratio_object(4, 2);
    let half = ratio_object(1, 2);
    let first_undefined = ratio_object(1, 0);
    let second_undefined = ratio_object(1, 0);
    assert!(!eql_words(&ctx, integral, half));
    assert!(!eql_words(&ctx, first_undefined, second_undefined));
}

#[test]
fn number_parts_cover_every_representation() {
    let (runtime, mut ctx) = context();
    let int = Integer::from_i128;
    let huge = test_value(int(1).ash(200).ok_or(ObjectError::Layout));
    let big = Number::from_integer(huge);
    assert!((test_value(big.to_f64()) - 2_f64.powi(200)).abs() <= 0.0);
    assert!((test_value(Number::Complex(2.5, 1.0).to_f64()) - 2.5).abs() <= 0.0);

    for zero in [
        Number::BigInteger(int(0)),
        Number::Ratio(int(0), int(3)),
        Number::Float(-0.0),
        Number::Complex(0.0, 0.0),
    ] {
        assert!(zero.is_zero(), "{zero:?}");
    }
    for nonzero in [Number::Complex(1.0, 0.0), Number::Complex(0.0, 1.0)] {
        assert!(!nonzero.is_zero(), "{nonzero:?}");
    }

    assert!(super::number::coprime_ratio(int(1), int(0)).is_none());
    assert!(matches!(
        super::number::coprime_ratio(int(0), int(5)),
        Some(Number::Integer(0))
    ));
    assert!(matches!(
        super::number::coprime_ratio(int(3), int(-1)),
        Some(Number::Integer(-3))
    ));
    assert!(matches!(
        super::number::coprime_ratio(int(3), int(-2)),
        Some(Number::Ratio(_, _))
    ));
    assert!(matches!(
        from_parts(int(1), int(0)),
        Err(ObjectError::TypeError)
    ));
    assert!(exact_parts(&Number::Float(1.0)).is_none());

    let oversized = test_value(word(&mut ctx, &runtime, big));
    assert_eq!(integer(&ctx, oversized), Err(ObjectError::TypeError));
    assert_eq!(
        word(&mut ctx, &runtime, Number::Ratio(int(1), int(0))),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn real_comparison_orders_floats_against_exact_values() {
    use super::number::compare_real;

    let exact = Number::Integer(5);
    let float = Number::Float;
    for (left, right, expected) in [
        (float(f64::NAN), exact.clone(), None),
        (exact.clone(), float(f64::NAN), None),
        (float(f64::INFINITY), exact.clone(), Some(Ordering::Greater)),
        (
            float(f64::NEG_INFINITY),
            exact.clone(),
            Some(Ordering::Less),
        ),
        (exact.clone(), float(f64::INFINITY), Some(Ordering::Less)),
        (
            exact.clone(),
            float(f64::NEG_INFINITY),
            Some(Ordering::Greater),
        ),
        (float(1e300), exact, Some(Ordering::Greater)),
        (float(-2.5), Number::Integer(-2), Some(Ordering::Less)),
        (float(0.0), Number::Integer(0), Some(Ordering::Equal)),
        (
            Number::Integer(0),
            float(f64::from_bits(1)),
            Some(Ordering::Less),
        ),
        (Number::Complex(1.0, 0.0), Number::Integer(1), None),
        (Number::Integer(1), Number::Complex(1.0, 0.0), None),
    ] {
        assert_eq!(
            test_value(compare_real(&left, &right)),
            expected,
            "{left:?} {right:?}"
        );
    }
}

#[test]
fn numeric_equality_compares_both_complex_components() {
    use super::number::numbers_equal;

    let complex = Number::Complex;
    let one = Number::Integer(1);
    for (left, right, expected) in [
        (complex(1.0, 2.0), complex(1.0, 2.0), true),
        (complex(1.0, 2.0), complex(3.0, 2.0), false),
        (complex(1.0, 2.0), complex(1.0, 3.0), false),
        (complex(f64::NAN, 0.0), complex(f64::NAN, 0.0), false),
        (complex(1.0, f64::NAN), complex(1.0, f64::NAN), false),
        (complex(1.0, 0.0), one.clone(), true),
        (one.clone(), complex(1.0, 0.0), true),
        (complex(2.0, 0.0), one.clone(), false),
        (complex(1.0, 2.0), one.clone(), false),
        (complex(f64::NAN, 0.0), one.clone(), false),
        (complex(1.0, f64::NAN), one, false),
    ] {
        assert_eq!(
            test_value(numbers_equal(&left, &right)),
            expected,
            "{left:?} {right:?}"
        );
    }
}

#[test]
fn number_conversion_propagates_allocation_failures() {
    let (runtime, _registered) = context();
    let mut ctx = ThreadContext::new();
    let int = Integer::from_i128;
    let huge = test_value(int(1).ash(200).ok_or(ObjectError::Layout));
    for value in [
        Number::Float(1.0),
        Number::Complex(1.0, 2.0),
        Number::Ratio(int(1), int(2)),
        Number::Integer(i128::MAX),
        Number::Ratio(huge.clone(), int(3)),
        Number::Ratio(int(1), huge),
    ] {
        assert!(
            word(&mut ctx, &runtime, value.clone()).is_err(),
            "{value:?}"
        );
    }
    assert_eq!(
        type_error(&mut ctx, &runtime, Word::NIL, "NUMBER"),
        ObjectError::TypeError
    );
}

#[test]
fn comparisons_return_truth_values_for_every_outcome() {
    let (runtime, mut ctx) = context();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let nan = test_value(word(&mut ctx, &runtime, Number::Float(f64::NAN)));
    let non_real = complex(&mut ctx, &runtime, 1.0, 1.0);

    for (args, expected) in [
        ([one, two], Word::TRUE),
        ([two, one], Word::NIL),
        ([nan, one], Word::NIL),
    ] {
        assert_eq!(test_value(less(&mut ctx, &runtime, &args)), expected);
    }
    assert_eq!(
        less(&mut ctx, &runtime, &[non_real]),
        Err(ObjectError::TypeError)
    );
    for (args, equality) in [([one, one], Word::TRUE), ([one, two], Word::NIL)] {
        assert_eq!(test_value(equal(&ctx, &runtime, &args)), equality);
        assert_eq!(test_value(eq(&ctx, &runtime, &args)), equality);
        assert_eq!(test_value(eql(&ctx, &runtime, &args)), equality);
        assert_ne!(test_value(not_equal(&ctx, &runtime, &args)), equality);
    }
    for extremum in [max, min] {
        test_value(extremum(&mut ctx, &runtime, &[two, one, two]));
        test_value(extremum(&mut ctx, &runtime, &[one, two, one]));
        assert_eq!(
            extremum(&mut ctx, &runtime, &[non_real]),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn eql_distinguishes_numeric_types_and_representations() {
    let (runtime, mut ctx) = context();
    let huge = test_value(Integer::from_i128(1).ash(200).ok_or(ObjectError::Layout));
    let mut object = |value: Number| test_value(word(&mut ctx, &runtime, value));
    let big = object(Number::BigInteger(huge.clone()));
    let big_copy = object(Number::BigInteger(huge));
    let float = object(Number::Float(1.0));
    let float_copy = object(Number::Float(1.0));
    let non_real = object(Number::Complex(1.0, 1.0));
    let non_real_copy = object(Number::Complex(1.0, 1.0));
    let halves = |numerator| Number::Ratio(Integer::from_i128(numerator), Integer::from_i128(2));
    let half = object(halves(1));
    let half_copy = object(halves(1));
    let three_halves = object(halves(3));
    let one = Word::fixnum(1);

    for (left, right) in [
        (one, one),
        (big, big_copy),
        (float, float_copy),
        (non_real, non_real_copy),
        (half, half_copy),
    ] {
        assert!(eql_words(&ctx, left, right));
    }
    for (left, right) in [
        (one, Word::fixnum(2)),
        (big, one),
        (one, big),
        (one, float),
        (half, three_halves),
        (Word::TRUE, Word::NIL),
    ] {
        assert!(!eql_words(&ctx, left, right));
    }
}

#[test]
fn numbers_round_trip_through_every_object_representation() {
    let (runtime, mut ctx) = context();
    let int = Integer::from_i128;
    let huge = test_value(int(1).ash(200).ok_or(ObjectError::Layout));
    for value in [
        Number::Integer(1),
        Number::Integer(-1),
        Number::Integer(i128::MAX),
        Number::BigInteger(huge),
        Number::Ratio(int(1), int(2)),
        Number::Float(0.5),
        Number::Complex(1.0, 2.0),
    ] {
        let magnitude = test_value(value.to_f64());
        let object = test_value(word(&mut ctx, &runtime, value));
        let read = test_value(number(&ctx, object));
        assert!(
            (test_value(read.to_f64()) - magnitude).abs() <= 0.0,
            "{read:?}"
        );
    }
    assert!(matches!(
        number(&ctx, Word::TRUE),
        Err(ObjectError::TypeError)
    ));
    let undefined: Word = test_value(ncl_object::make_ratio(
        &mut ctx,
        &runtime,
        Word::fixnum(1),
        Word::fixnum(0),
    ))
    .into();
    assert!(matches!(
        number(&ctx, undefined),
        Err(ObjectError::TypeError)
    ));
    assert_eq!(integer(&ctx, Word::fixnum(1)), Ok(1));
    assert_eq!(integer(&ctx, Word::TRUE), Err(ObjectError::TypeError));
    for value in [
        Number::Integer(1),
        Number::BigInteger(int(1)),
        Number::Ratio(int(1), int(2)),
    ] {
        assert!(exact_parts(&value).is_some(), "{value:?}");
    }
    assert!(exact_parts(&Number::Complex(1.0, 1.0)).is_none());
    for (numerator, denominator) in [(2, 4), (4, 2), (3, 1)] {
        test_value(from_parts(int(numerator), int(denominator)));
    }
}

#[test]
fn objects_with_non_numeric_components_are_type_errors() {
    let (runtime, mut ctx) = context();
    let one = Word::fixnum(1);
    for (first, second) in [(Word::TRUE, one), (one, Word::TRUE)] {
        let rational: Word =
            test_value(ncl_object::make_ratio(&mut ctx, &runtime, first, second)).into();
        assert!(matches!(
            number(&ctx, rational),
            Err(ObjectError::TypeError)
        ));
        let non_real: Word =
            test_value(ncl_object::make_complex(&mut ctx, &runtime, first, second)).into();
        assert!(matches!(
            number(&ctx, non_real),
            Err(ObjectError::TypeError)
        ));
    }
}

#[test]
fn a_zero_denominator_is_never_stored() {
    let (runtime, mut ctx) = context();
    let value = Number::Ratio(Integer::from_i128(1), Integer::from_i128(0));
    assert!(matches!(
        word(&mut ctx, &runtime, value),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn a_corrupt_bignum_is_a_layout_error_not_a_type_error() {
    let (runtime, mut ctx) = context();
    let value = bignum(&mut ctx, &runtime, 1 << 100);
    test_value(ncl_object::put(
        &mut ctx,
        value,
        ncl_object::number_offset::LIMB_COUNT,
        Word::NIL,
    ));
    assert!(matches!(number(&ctx, value), Err(ObjectError::Layout)));
    assert!(matches!(
        integer_value(&ctx, value),
        Err(ObjectError::Layout)
    ));
    assert!(matches!(
        integer(&ctx, Word::NIL),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn complex_numbers_have_a_real_part_and_no_order() {
    let complex = Number::Complex(2.0, 3.0);
    assert!(matches!(
        complex.to_f64(),
        Ok(value) if value.to_bits() == 2.0_f64.to_bits()
    ));
    let zero = Number::Integer(0);
    assert!(matches!(number::compare_real(&complex, &zero), Ok(None)));
    assert!(matches!(number::compare_real(&zero, &complex), Ok(None)));
}

#[test]
fn an_exhausted_heap_fails_ratio_and_complex_construction() {
    let (runtime, mut ctx) = context();
    let big = Integer::from_i128(1)
        .ash(100)
        .unwrap_or_else(|| Integer::from_i128(1));
    let odd = big.add(&Integer::from_i128(1)).unwrap_or_else(|| big.clone());
    for value in [Number::Ratio(odd, big), Number::Complex(1.0, 2.0)] {
        for successful in 0..=3 {
            test_value(
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(successful)
                    .map_err(ObjectError::Storage),
            );
            let result = number::word(&mut ctx, &runtime, value.clone());
            test_value(
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(usize::MAX)
                    .map_err(ObjectError::Storage),
            );
            assert_eq!(
                matches!(result, Err(ObjectError::Storage(_))),
                successful < 3,
                "{value:?} after {successful} allocations: {result:?}"
            );
        }
    }
}

#[test]
fn the_float_value_of_a_complex_number_is_its_real_part() {
    let exact = Number::ExactComplex(Box::new([Number::Integer(3), Number::Integer(4)]));
    for value in [exact, Number::Complex(3.0, 4.0)] {
        assert_eq!(test_value(value.to_f64()).to_bits(), 3.0_f64.to_bits());
    }
}
