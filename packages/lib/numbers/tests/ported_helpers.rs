#![expect(
    clippy::float_cmp,
    clippy::unwrap_used,
    reason = "the test checks float comparisons, rooted arguments, and valid helper fixtures"
)]
//! Tests for numeric float helpers and for constants included from their source module.

#[path = "../src/constants.rs"]
mod constants;

use ncl_object::{
    FunctionObject, MultipleValues, ObjectRef, Runtime, ThreadContext, Word, classify_object,
    double_value, make_complex, make_double,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    (runtime, ctx)
}

fn call(
    name: &str,
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    values: &mut MultipleValues,
) -> Word {
    let roots = ncl_object::HeapRootedWords::new(ctx, args).unwrap();
    let function =
        FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
    let args = roots
        .iter()
        .map(ncl_object::HeapRootedWord::get)
        .collect::<Vec<_>>();
    runtime
        .call_builtin_if_registered(ctx, function, &args, values)
        .unwrap()
        .unwrap()
}

#[test]
fn binary64_helpers_keep_explicit_boundaries() {
    let (runtime, mut ctx) = setup();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let mut value = make_double(&mut ctx, &runtime, 1.5).unwrap().into();
    let token = ncl_object::push_root(&mut ctx, &mut value);
    let mut values = MultipleValues::new();
    let result = call("DECODE-FLOAT", &runtime, &mut ctx, &[value], &mut values);
    assert!(
        (double_value(
            &ctx,
            ncl_object::DoubleFloat::from_word(values.as_slice()[0])
        )
        .unwrap()
            - 0.75)
            .abs()
            < 1e-15
    );
    assert_eq!(result, values.as_slice()[0]);
    assert_eq!(values.as_slice()[1], Word::fixnum(1));
    let scaled = call(
        "SCALE-FLOAT",
        &runtime,
        &mut ctx,
        &[value, Word::fixnum(2)],
        &mut values,
    );
    assert!(
        (double_value(&ctx, ncl_object::DoubleFloat::from_word(scaled)).unwrap() - 6.0).abs()
            < 1e-15
    );
    assert_eq!(
        call("FLOAT-DIGITS", &runtime, &mut ctx, &[value], &mut values),
        Word::fixnum(53)
    );
    assert_eq!(
        call("FLOAT-RADIX", &runtime, &mut ctx, &[value], &mut values),
        Word::fixnum(2)
    );
    assert!(ncl_object::pop_root(&mut ctx, token));
}

#[test]
fn binary64_allocations_survive_gc_stress_and_strict_forwarding() {
    let (runtime, mut ctx) = setup();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let mut value = make_double(&mut ctx, &runtime, 1.5).unwrap().into();
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let token = ncl_object::push_root(&mut ctx, &mut value);

    let mut values = MultipleValues::new();
    let decoded = call("DECODE-FLOAT", &runtime, &mut ctx, &[value], &mut values);
    assert_eq!(decoded, values.as_slice()[0]);
    assert_eq!(values.as_slice()[1], Word::fixnum(1));

    let decoded = call(
        "INTEGER-DECODE-FLOAT",
        &runtime,
        &mut ctx,
        &[value],
        &mut values,
    );
    assert_eq!(decoded, values.as_slice()[0]);
    assert!(ncl_object::pop_root(&mut ctx, token));
}

#[test]
fn complex_helpers_return_zero_imaginary_and_conjugate() {
    let (runtime, mut ctx) = setup();
    ncl_lib_numbers::register(&runtime, &mut ctx).unwrap();
    let mut real = make_double(&mut ctx, &runtime, 2.0).unwrap().into();
    let real_root = ncl_object::push_root(&mut ctx, &mut real);
    let mut imag = make_double(&mut ctx, &runtime, 3.0).unwrap().into();
    let imag_root = ncl_object::push_root(&mut ctx, &mut imag);
    let complex = make_complex(&mut ctx, &runtime, real, imag).unwrap().into();
    let call_complex = |ctx: &mut ThreadContext, name: &str, args: &[Word]| {
        let roots = ncl_object::HeapRootedWords::new(ctx, args).unwrap();
        let function =
            FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap();
        let args = roots
            .iter()
            .map(ncl_object::HeapRootedWord::get)
            .collect::<Vec<_>>();
        runtime.call_builtin(ctx, function, &args).unwrap()
    };
    let result = call_complex(&mut ctx, "CONJUGATE", &[complex]);
    assert!(matches!(
        classify_object(&ctx, result),
        ObjectRef::Complex(_)
    ));
    let imag_part = call_complex(&mut ctx, "IMAGPART", &[result]);
    assert!(
        (double_value(&ctx, ncl_object::DoubleFloat::from_word(imag_part)).unwrap() + 3.0).abs()
            < 1e-15
    );
    let zero = call_complex(&mut ctx, "IMAGPART", &[real]);
    assert_eq!(
        double_value(&ctx, ncl_object::DoubleFloat::from_word(zero)).unwrap(),
        0.0
    );
    assert!(ncl_object::pop_root(&mut ctx, imag_root));
    assert!(ncl_object::pop_root(&mut ctx, real_root));
}

#[test]
fn constants_register_with_binary64_values() {
    let (runtime, mut ctx) = setup();
    constants::register(&mut ctx, &runtime).unwrap();
    let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let symbol = ncl_object::Package::from_word(package)
        .intern(&mut ctx, &runtime, "PI")
        .unwrap()
        .0;
    let value = ncl_object::symbol_value(&ctx, symbol).unwrap();
    assert!(
        (double_value(&ctx, ncl_object::DoubleFloat::from_word(value)).unwrap()
            - std::f64::consts::PI)
            .abs()
            < 1e-15
    );
}
