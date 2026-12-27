#![expect(
    clippy::unwrap_used,
    reason = "tests assert on exact rational and complex numeric behavior"
)]
//! Tests for rational and complex numeric representations and arithmetic.

use ncl_object::{
    FunctionObject, ObjectError, ObjectRef, Ratio, Runtime, ThreadContext, Word, classify_object,
    double_value, make_double, ratio_denominator, ratio_numerator,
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
    let roots = ncl_object::HeapRootedWords::new(ctx, args)?;
    let package = if name == "RATIONALIZE-WITHIN" {
        "NCL-EXT"
    } else {
        "COMMON-LISP"
    };
    let function = FunctionObject::try_from(runtime.function(ctx, package, name).unwrap()).unwrap();
    let args = roots
        .iter()
        .map(ncl_object::HeapRootedWord::get)
        .collect::<Vec<_>>();
    runtime.call_builtin(ctx, function, &args)
}

fn assert_ratio(ctx: &ThreadContext, value: Word, numerator: i64, denominator: i64) {
    let ObjectRef::Ratio(ratio) = classify_object(ctx, value) else {
        panic!("expected ratio, got {:?}", classify_object(ctx, value));
    };
    let ratio = Ratio::from_word(ratio);
    assert_eq!(
        ratio_numerator(ctx, ratio).unwrap().as_fixnum(),
        Some(numerator)
    );
    assert_eq!(
        ratio_denominator(ctx, ratio).unwrap().as_fixnum(),
        Some(denominator)
    );
}

fn double(ctx: &ThreadContext, value: Word) -> f64 {
    double_value(ctx, ncl_object::DoubleFloat::from_word(value)).unwrap()
}

#[test]
fn rational_builtins_keep_exact_and_tolerant_float_results() {
    let (runtime, mut ctx) = setup();
    let mut tenth = make_double(&mut ctx, &runtime, 0.1).unwrap().into();
    let tenth_root = ncl_object::push_root(&mut ctx, &mut tenth);

    let exact = call(&runtime, &mut ctx, "RATIONAL", &[tenth]).unwrap();
    assert_ratio(&ctx, exact, 3_602_879_701_896_397, 36_028_797_018_963_968);

    let mut tolerance = make_double(&mut ctx, &runtime, 0.01).unwrap().into();
    let tolerance_root = ncl_object::push_root(&mut ctx, &mut tolerance);
    let approximated = call(
        &runtime,
        &mut ctx,
        "RATIONALIZE-WITHIN",
        &[tenth, tolerance],
    )
    .unwrap();
    assert_ratio(&ctx, approximated, 1, 10);
    assert!(ncl_object::pop_root(&mut ctx, tolerance_root));
    assert!(ncl_object::pop_root(&mut ctx, tenth_root));
}

#[test]
fn rational_builtins_reject_nonfinite_values_and_negative_tolerance() {
    let (runtime, mut ctx) = setup();
    for value in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let mut input = make_double(&mut ctx, &runtime, value).unwrap().into();
        let input_root = ncl_object::push_root(&mut ctx, &mut input);
        assert_eq!(
            call(&runtime, &mut ctx, "RATIONAL", &[input]),
            Err(ObjectError::TypeError),
            "RATIONAL({value})"
        );
        assert_eq!(
            call(&runtime, &mut ctx, "RATIONALIZE", &[input]),
            Err(ObjectError::TypeError),
            "RATIONALIZE({value})"
        );
        assert!(ncl_object::pop_root(&mut ctx, input_root));
    }

    let mut tenth = make_double(&mut ctx, &runtime, 0.1).unwrap().into();
    let tenth_root = ncl_object::push_root(&mut ctx, &mut tenth);
    let mut negative_tolerance = make_double(&mut ctx, &runtime, -0.01).unwrap().into();
    let tolerance_root = ncl_object::push_root(&mut ctx, &mut negative_tolerance);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "RATIONALIZE-WITHIN",
            &[tenth, negative_tolerance]
        ),
        Err(ObjectError::TypeError)
    );
    assert!(ncl_object::pop_root(&mut ctx, tolerance_root));
    assert!(ncl_object::pop_root(&mut ctx, tenth_root));
}

#[test]
fn complex_builtins_preserve_real_identity_and_conjugate_components() {
    let (runtime, mut ctx) = setup();
    let real = Word::fixnum(3);
    let zero = Word::fixnum(0);
    let collapsed = call(&runtime, &mut ctx, "COMPLEX", &[real, zero]).unwrap();
    assert_eq!(collapsed, real);

    let real_part = call(&runtime, &mut ctx, "REALPART", &[collapsed]).unwrap();
    assert_eq!(real_part.as_fixnum(), Some(3));
    let imaginary_part = call(&runtime, &mut ctx, "IMAGPART", &[collapsed]).unwrap();
    assert_eq!(imaginary_part.as_fixnum(), Some(0));

    let mut real = make_double(&mut ctx, &runtime, 3.0).unwrap().into();
    let real_root = ncl_object::push_root(&mut ctx, &mut real);
    let mut imaginary = make_double(&mut ctx, &runtime, 4.0).unwrap().into();
    let imaginary_root = ncl_object::push_root(&mut ctx, &mut imaginary);
    let mut complex = call(&runtime, &mut ctx, "COMPLEX", &[real, imaginary]).unwrap();
    let complex_root = ncl_object::push_root(&mut ctx, &mut complex);

    let mut conjugate = call(&runtime, &mut ctx, "CONJUGATE", &[complex]).unwrap();
    let conjugate_root = ncl_object::push_root(&mut ctx, &mut conjugate);
    assert!(matches!(
        classify_object(&ctx, conjugate),
        ObjectRef::Complex(_)
    ));
    let real_part = call(&runtime, &mut ctx, "REALPART", &[conjugate]).unwrap();
    assert_eq!(double(&ctx, real_part).to_bits(), 3.0_f64.to_bits());
    let imaginary_part = call(&runtime, &mut ctx, "IMAGPART", &[conjugate]).unwrap();
    assert_eq!(double(&ctx, imaginary_part).to_bits(), (-4.0_f64).to_bits());

    assert!(ncl_object::pop_root(&mut ctx, conjugate_root));
    assert!(ncl_object::pop_root(&mut ctx, complex_root));
    assert!(ncl_object::pop_root(&mut ctx, imaginary_root));
    assert!(ncl_object::pop_root(&mut ctx, real_root));
}

#[test]
fn complex_ratio_components_survive_collection_during_construction() {
    let (runtime, mut ctx) = setup();
    let mut ratio = ncl_object::make_ratio(&mut ctx, &runtime, Word::fixnum(-1), Word::fixnum(2))
        .unwrap()
        .into();
    let ratio_root = ncl_object::push_root(&mut ctx, &mut ratio);
    let mut float = make_double(&mut ctx, &runtime, 1.0).unwrap().into();
    let float_root = ncl_object::push_root(&mut ctx, &mut float);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut exact = call(&runtime, &mut ctx, "COMPLEX", &[ratio, Word::fixnum(1)]).unwrap();
    let exact_root = ncl_object::push_root(&mut ctx, &mut exact);
    let mut mixed = call(&runtime, &mut ctx, "COMPLEX", &[ratio, float]).unwrap();
    let mixed_root = ncl_object::push_root(&mut ctx, &mut mixed);
    let exact_real = ncl_object::complex_real(&ctx, ncl_object::Complex::from_word(exact)).unwrap();
    assert_ratio(&ctx, exact_real, -1, 2);
    let mixed_real = ncl_object::complex_real(&ctx, ncl_object::Complex::from_word(mixed)).unwrap();
    assert_eq!(double(&ctx, mixed_real).to_bits(), (-0.5_f64).to_bits());
    assert!(ncl_object::pop_root(&mut ctx, mixed_root));
    assert!(ncl_object::pop_root(&mut ctx, exact_root));
    assert!(ncl_object::pop_root(&mut ctx, float_root));
    assert!(ncl_object::pop_root(&mut ctx, ratio_root));
}

#[test]
fn complex_consumers_reject_invalid_numeric_components() {
    let (runtime, mut ctx) = setup();
    let mut float = make_double(&mut ctx, &runtime, 1.0).unwrap().into();
    let float_root = ncl_object::push_root(&mut ctx, &mut float);

    for (numerator, denominator) in [
        (Word::NIL, Word::fixnum(2)),
        (Word::fixnum(1), Word::NIL),
        (Word::fixnum(1), Word::fixnum(0)),
    ] {
        let mut ratio = ncl_object::make_ratio(&mut ctx, &runtime, numerator, denominator)
            .unwrap()
            .into();
        let ratio_root = ncl_object::push_root(&mut ctx, &mut ratio);
        assert!(call(&runtime, &mut ctx, "COMPLEX", &[ratio, float]).is_err());
        assert!(call(&runtime, &mut ctx, "COMPLEX", &[float, ratio]).is_err());
        if numerator == Word::NIL {
            assert!(call(&runtime, &mut ctx, "COMPLEX", &[Word::fixnum(1), ratio]).is_err());
        }
        assert!(ncl_object::pop_root(&mut ctx, ratio_root));
    }

    for (real, imaginary) in [(Word::NIL, Word::fixnum(1)), (Word::fixnum(1), Word::NIL)] {
        let mut complex = ncl_object::make_complex(&mut ctx, &runtime, real, imaginary)
            .unwrap()
            .into();
        let complex_root = ncl_object::push_root(&mut ctx, &mut complex);
        assert!(call(&runtime, &mut ctx, "PHASE", &[complex]).is_err());
        if imaginary == Word::NIL {
            assert!(call(&runtime, &mut ctx, "CONJUGATE", &[complex]).is_err());
        }
        assert!(ncl_object::pop_root(&mut ctx, complex_root));
    }
    assert!(ncl_object::pop_root(&mut ctx, float_root));
}
