#![expect(clippy::unwrap_used, reason = "tests assert exact float conversions")]
//! `RATIONAL` and `RATIONALIZE` are exact for every finite float.

use ncl_object::{
    Bignum, DoubleFloat, FunctionObject, ObjectError, ObjectRef, Ratio, Runtime, ThreadContext,
    Word, bignum_limbs, classify_object, double_value, make_double, ratio_denominator,
    ratio_numerator,
};

const NAMES: [&str; 2] = ["RATIONAL", "RATIONALIZE"];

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
    let package = if name == "RATIONALIZE-WITHIN" {
        "NCL-EXT"
    } else {
        "COMMON-LISP"
    };
    let function = FunctionObject::try_from(runtime.function(ctx, package, name).unwrap()).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn float(ctx: &mut ThreadContext, runtime: &Runtime, value: f64) -> Word {
    make_double(ctx, runtime, value).unwrap().into()
}

#[test]
fn integral_floats_become_integers() {
    let (runtime, mut ctx) = setup();
    for name in NAMES {
        for value in [-10_000_i32, -1, 0, 1, 10_000] {
            let input = float(&mut ctx, &runtime, f64::from(value));
            let result = call(&runtime, &mut ctx, name, &[input]).unwrap();
            assert_eq!(result, Word::fixnum(i64::from(value)), "{name} {value}");
        }
        let negative_zero = float(&mut ctx, &runtime, -0.0);
        let result = call(&runtime, &mut ctx, name, &[negative_zero]).unwrap();
        assert_eq!(result, Word::fixnum(0), "{name}");
    }
}

#[test]
fn small_floats_round_trip_through_an_exact_ratio() {
    let (runtime, mut ctx) = setup();
    for name in NAMES {
        for value in [
            2_f64.powi(-130),
            -1e-300,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            -f64::from_bits(3),
        ] {
            let input = float(&mut ctx, &runtime, value);
            let exact = call(&runtime, &mut ctx, name, &[input]).unwrap();
            assert!(
                matches!(classify_object(&ctx, exact), ObjectRef::Ratio(_)),
                "{name} {value}"
            );
            let back = call(&runtime, &mut ctx, "FLOAT", &[exact]).unwrap();
            let back = double_value(&ctx, DoubleFloat::from_word(back)).unwrap();
            assert_eq!(back.to_bits(), value.to_bits(), "{name} {value}");
        }
    }
}

#[test]
fn the_smallest_subnormal_is_one_over_two_to_the_1074() {
    let (runtime, mut ctx) = setup();
    let input = float(&mut ctx, &runtime, f64::from_bits(1));
    let result = call(&runtime, &mut ctx, "RATIONAL", &[input]).unwrap();
    let ObjectRef::Ratio(result) = classify_object(&ctx, result) else {
        panic!("expected a ratio")
    };
    let result = Ratio::from_word(result);
    assert_eq!(ratio_numerator(&ctx, result).unwrap(), Word::fixnum(1));
    let denominator = ratio_denominator(&ctx, result).unwrap();
    let mut expected = vec![0_u32; 34];
    expected[33] = 1 << 18;
    assert_eq!(
        bignum_limbs(&ctx, Bignum::from_word(denominator)).unwrap(),
        expected
    );
}

#[test]
fn a_tolerance_must_be_a_float_and_zero_needs_no_approximation() {
    let (runtime, mut ctx) = setup();
    let zero = float(&mut ctx, &runtime, 0.0);
    let tenth = float(&mut ctx, &runtime, 0.1);
    let result = call(&runtime, &mut ctx, "RATIONALIZE-WITHIN", &[zero, tenth]);
    assert_eq!(result, Ok(Word::fixnum(0)));
    for tolerance in [Word::fixnum(1), Word::TRUE] {
        let result = call(
            &runtime,
            &mut ctx,
            "RATIONALIZE-WITHIN",
            &[tenth, tolerance],
        );
        assert_eq!(result, Err(ObjectError::TypeError));
    }
}

#[test]
fn rationalize_takes_one_argument_and_the_tolerance_form_two() {
    let (runtime, mut ctx) = setup();
    let one = Word::fixnum(1);
    for (package, name, arity) in [
        ("COMMON-LISP", "RATIONALIZE", 1),
        ("NCL-EXT", "RATIONALIZE-WITHIN", 2),
    ] {
        let function = runtime.function(&mut ctx, package, name).unwrap();
        let function = FunctionObject::try_from(function).unwrap();
        for count in 0..=3 {
            let result = runtime.call_builtin(&mut ctx, function, &vec![one; count]);
            if count == arity {
                assert_eq!(result, Ok(one), "{name}");
                continue;
            }
            assert_eq!(result, Err(ObjectError::TypeError), "{name} {count}");
            let condition = ctx.take_pending_condition().unwrap();
            let class = ncl_conditions::condition_class_of(&ctx, condition).unwrap();
            let expected = ncl_conditions::ConditionIdentifier::ProgramError
                .class(&mut ctx, &runtime)
                .unwrap();
            assert_eq!(class.as_word(), expected.as_word(), "{name} {count}");
        }
    }
}
