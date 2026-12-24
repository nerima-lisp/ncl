//! Tests remainder, GCD, LCM, and integer-square-root builtins.

#![expect(
    clippy::unwrap_used,
    reason = "tests assert on remainder and integer-root behavior for valid numeric fixtures"
)]

use ncl_object::{
    FunctionObject, ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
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
fn integer(ctx: &ThreadContext, word: Word) -> i128 {
    match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => i128::from(value),
        other => panic!("expected fixnum, got {other:?}"),
    }
}
fn assert_integer_call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
    expected: i128,
) {
    let result = call(runtime, ctx, name, args).unwrap();
    assert_eq!(integer(ctx, result), expected, "{name}");
}

#[test]
fn mod_and_rem_preserve_common_lisp_sign_rules() {
    let (runtime, mut ctx) = setup();
    assert_integer_call(
        &runtime,
        &mut ctx,
        "MOD",
        &[Word::fixnum(-7), Word::fixnum(2)],
        1,
    );
    assert_integer_call(
        &runtime,
        &mut ctx,
        "REM",
        &[Word::fixnum(-7), Word::fixnum(2)],
        -1,
    );
    assert_integer_call(
        &runtime,
        &mut ctx,
        "MOD",
        &[Word::fixnum(7), Word::fixnum(-2)],
        -1,
    );
}

#[test]
fn remainder_rejects_zero_divisor() {
    let (runtime, mut ctx) = setup();
    for name in ["MOD", "REM"] {
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                name,
                &[Word::fixnum(5), Word::fixnum(0)]
            ),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
}

#[test]
fn remainder_rejects_a_ratio_divisor_that_underflows_to_zero() {
    let (runtime, mut ctx) = setup();
    let mut limbs = [0; 35];
    limbs[34] = 1 << 12;
    let huge = ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &limbs)
        .unwrap()
        .into();
    let divisor = call(&runtime, &mut ctx, "/", &[Word::fixnum(1), huge]).unwrap();
    let dividend = ncl_object::make_double(&mut ctx, &runtime, 1.0)
        .unwrap()
        .into();
    for name in ["MOD", "REM"] {
        assert_eq!(
            call(&runtime, &mut ctx, name, &[dividend, divisor]),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
}

#[test]
fn gcd_lcm_and_isqrt_cover_identity_and_boundaries() {
    let (runtime, mut ctx) = setup();
    assert_integer_call(&runtime, &mut ctx, "GCD", &[], 0);
    assert_integer_call(
        &runtime,
        &mut ctx,
        "GCD",
        &[Word::fixnum(-18), Word::fixnum(24)],
        6,
    );
    assert_integer_call(&runtime, &mut ctx, "LCM", &[], 1);
    assert_integer_call(
        &runtime,
        &mut ctx,
        "LCM",
        &[Word::fixnum(-6), Word::fixnum(8)],
        24,
    );
    assert_integer_call(&runtime, &mut ctx, "ISQRT", &[Word::fixnum(15)], 3);
    assert_integer_call(&runtime, &mut ctx, "ISQRT", &[Word::fixnum(16)], 4);
    assert_eq!(
        call(&runtime, &mut ctx, "ISQRT", &[Word::fixnum(-1)]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn gcd_and_lcm_accept_bignums_and_zero() {
    let (runtime, mut ctx) = setup();
    for negative in [false, true] {
        let huge = ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, negative, &[0, 0, 0, 16])
            .unwrap()
            .into();
        assert_integer_call(&runtime, &mut ctx, "GCD", &[huge, Word::fixnum(12)], 4);
    }
    for args in [[0, 5], [5, 0]] {
        let args = args.map(Word::fixnum);
        assert_integer_call(&runtime, &mut ctx, "LCM", &args, 0);
    }
}
