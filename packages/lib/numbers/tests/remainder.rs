//! Tests remainder, GCD, LCM, and integer-square-root builtins.

#![expect(
    clippy::unwrap_used,
    reason = "tests assert on remainder and integer-root behavior for valid numeric fixtures"
)]

use ncl_object::{
    Bignum, FunctionObject, ObjectError, ObjectRef, Runtime, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object, make_bignum_from_limbs,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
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

fn big(runtime: &Runtime, ctx: &mut ThreadContext, negative: bool, limbs: &[u32]) -> Word {
    make_bignum_from_limbs(ctx, runtime, negative, limbs)
        .unwrap()
        .into()
}
fn assert_bignum(ctx: &ThreadContext, word: Word, limbs: &[u32]) {
    let bignum = Bignum::from_word(word);
    assert!(!bignum_sign(ctx, bignum).unwrap());
    assert_eq!(bignum_limbs(ctx, bignum).unwrap(), limbs);
}

#[test]
fn gcd_and_lcm_accept_integers_wider_than_128_bits() {
    let (runtime, mut ctx) = setup();
    // -3 * 2^200 and 5 * 2^199.
    let left = big(&runtime, &mut ctx, true, &[0, 0, 0, 0, 0, 0, 0x300]);
    let right = big(&runtime, &mut ctx, false, &[0, 0, 0, 0, 0, 0, 0x280]);
    let divisor = call(&runtime, &mut ctx, "GCD", &[left, right]).unwrap();
    assert_bignum(&ctx, divisor, &[0, 0, 0, 0, 0, 0, 0x80]);
    let left = big(&runtime, &mut ctx, true, &[0, 0, 0, 0, 0, 0, 0x300]);
    let right = big(&runtime, &mut ctx, false, &[0, 0, 0, 0, 0, 0, 0x280]);
    let multiple = call(&runtime, &mut ctx, "LCM", &[left, right]).unwrap();
    assert_bignum(&ctx, multiple, &[0, 0, 0, 0, 0, 0, 0xf00]);
    let wide = big(&runtime, &mut ctx, false, &[0, 0, 0, 0, 0, 0, 1]);
    assert_integer_call(&runtime, &mut ctx, "LCM", &[wide, Word::fixnum(0)], 0);
}

#[test]
fn gcd_of_the_most_negative_i128_is_its_magnitude() {
    let (runtime, mut ctx) = setup();
    let minimum = big(&runtime, &mut ctx, true, &[0, 0, 0, 0x8000_0000]);
    let result = call(&runtime, &mut ctx, "GCD", &[minimum]).unwrap();
    assert_bignum(&ctx, result, &[0, 0, 0, 0x8000_0000]);
}

#[test]
fn isqrt_rounds_down_on_both_sides_of_a_wide_square() {
    let (runtime, mut ctx) = setup();
    // 2^400 has the exact root 2^200, and 2^400 - 1 the root 2^200 - 1.
    let mut square = [0; 13];
    square[12] = 0x1_0000;
    let square = big(&runtime, &mut ctx, false, &square);
    let root = call(&runtime, &mut ctx, "ISQRT", &[square]).unwrap();
    assert_bignum(&ctx, root, &[0, 0, 0, 0, 0, 0, 0x100]);
    let mut below = [u32::MAX; 13];
    below[12] = 0xffff;
    let below = big(&runtime, &mut ctx, false, &below);
    let root = call(&runtime, &mut ctx, "ISQRT", &[below]).unwrap();
    assert_bignum(
        &ctx,
        root,
        &[
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            0xff,
        ],
    );
    assert_integer_call(&runtime, &mut ctx, "ISQRT", &[Word::fixnum(0)], 0);
    assert_integer_call(&runtime, &mut ctx, "ISQRT", &[Word::fixnum(1)], 1);
    let negative = big(&runtime, &mut ctx, true, &[0, 0, 0, 0, 1]);
    assert_eq!(
        call(&runtime, &mut ctx, "ISQRT", &[negative]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn isqrt_of_a_four_hundred_digit_integer_is_the_floor_of_its_root() {
    let (runtime, mut ctx) = setup();
    let args = [Word::fixnum(10), Word::fixnum(400)];
    let power = call(&runtime, &mut ctx, "EXPT", &args).unwrap();
    let value = call(&runtime, &mut ctx, "*", &[power, Word::fixnum(5)]).unwrap();
    let root = call(&runtime, &mut ctx, "ISQRT", &[value]).unwrap();
    let square = call(&runtime, &mut ctx, "*", &[root, root]).unwrap();
    let next = call(&runtime, &mut ctx, "+", &[root, Word::fixnum(1)]).unwrap();
    let above = call(&runtime, &mut ctx, "*", &[next, next]).unwrap();
    let ordered = call(&runtime, &mut ctx, "<=", &[square, value]).unwrap();
    assert_eq!(ordered, Word::TRUE);
    let ordered = call(&runtime, &mut ctx, "<", &[value, above]).unwrap();
    assert_eq!(ordered, Word::TRUE);
}

#[test]
fn gcd_and_lcm_of_four_hundred_digit_integers_recover_their_factors() {
    let (runtime, mut ctx) = setup();
    // Powers of two and three are coprime, so the common factor is 10^300.
    let mut power = |base: i64, exponent: i64| {
        let args = [Word::fixnum(base), Word::fixnum(exponent)];
        call(&runtime, &mut ctx, "EXPT", &args).unwrap()
    };
    let (common, left, right) = (power(10, 300), power(2, 401), power(3, 253));
    let first = call(&runtime, &mut ctx, "*", &[common, left]).unwrap();
    let second = call(&runtime, &mut ctx, "*", &[common, right]).unwrap();
    let multiple = call(&runtime, &mut ctx, "*", &[first, right]).unwrap();
    for (name, expected) in [("GCD", common), ("LCM", multiple)] {
        let result = call(&runtime, &mut ctx, name, &[first, second]).unwrap();
        let equal = call(&runtime, &mut ctx, "=", &[result, expected]).unwrap();
        assert_eq!(equal, Word::TRUE, "{name}");
    }
}
