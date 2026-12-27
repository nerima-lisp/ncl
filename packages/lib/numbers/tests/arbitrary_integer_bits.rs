#![expect(
    clippy::unwrap_used,
    reason = "tests assert on numeric builtin behavior with known-valid integer fixtures"
)]
//! Bitwise operations on integers wider than 128 bits.

use ncl_object::{
    FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_bignum_from_limbs,
};

type Operand = (bool, &'static [u32]);

const TWO_TO_200: &[u32] = &[0, 0, 0, 0, 0, 0, 0x100];
const TWO_TO_200_MINUS_ONE: &[u32] = &[
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    0xff,
];
const TWO_TO_200_PLUS_ONE: &[u32] = &[1, 0, 0, 0, 0, 0, 0x100];
const TWO_TO_201_MINUS_ONE: &[u32] = &[
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    u32::MAX,
    0x1ff,
];

const MIXED_BITS: Operand = (false, &[0x1234_5678, 0, 0x9abc_def0, 7, 0, 0x8000_0001]);

const OPERANDS: &[Operand] = &[
    (false, &[]),
    (false, &[5]),
    (true, &[1]),
    (true, &[6]),
    (false, &[u32::MAX, u32::MAX, u32::MAX, 0x7fff_ffff]),
    (false, &[0, 0, 0, 0x8000_0000]),
    (true, &[0, 0, 0, 0x8000_0000]),
    (true, &[1, 0, 0, 0x8000_0000]),
    (false, &[0, 0, 0, 0, 1]),
    (true, &[0, 0, 0, 0, 1]),
    MIXED_BITS,
    (true, &[0, 0x0f0f_0f0f, 0, u32::MAX, 0x8000_0000]),
    (false, TWO_TO_200),
    (true, TWO_TO_200),
    (false, TWO_TO_201_MINUS_ONE),
];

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
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function).unwrap(), args)
}

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Word {
    try_call(runtime, ctx, name, args).unwrap()
}

fn integer(runtime: &Runtime, ctx: &mut ThreadContext, (negative, limbs): Operand) -> Word {
    if let [] | [_] = limbs {
        let magnitude = limbs.first().map_or(0, |limb| i64::from(*limb));
        return Word::fixnum(if negative { -magnitude } else { magnitude });
    }
    make_bignum_from_limbs(ctx, runtime, negative, limbs)
        .unwrap()
        .into()
}

fn assert_integer(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    actual: Word,
    expected: Word,
    label: &str,
) {
    assert_eq!(
        call(runtime, ctx, "=", &[actual, expected]),
        Word::TRUE,
        "{label}"
    );
}

#[test]
fn logand_keeps_a_bit_above_128() {
    let (runtime, mut ctx) = setup();
    let bit = integer(&runtime, &mut ctx, (false, TWO_TO_200));
    let mask = integer(&runtime, &mut ctx, (false, TWO_TO_201_MINUS_ONE));
    let actual = call(&runtime, &mut ctx, "LOGAND", &[bit, mask]);
    assert_integer(&runtime, &mut ctx, actual, bit, "(logand 2^200 2^201-1)");
}

#[test]
fn bitwise_operations_satisfy_the_arithmetic_identities() {
    let (runtime, mut ctx) = setup();
    for &left in OPERANDS {
        for &right in OPERANDS {
            let label = format!("{left:?} {right:?}");
            let a = integer(&runtime, &mut ctx, left);
            let b = integer(&runtime, &mut ctx, right);
            let and = call(&runtime, &mut ctx, "LOGAND", &[a, b]);
            let or = call(&runtime, &mut ctx, "LOGIOR", &[a, b]);
            let xor = call(&runtime, &mut ctx, "LOGXOR", &[a, b]);

            let actual = call(&runtime, &mut ctx, "+", &[and, or]);
            let expected = call(&runtime, &mut ctx, "+", &[a, b]);
            assert_integer(&runtime, &mut ctx, actual, expected, &label);
            let expected = call(&runtime, &mut ctx, "-", &[or, and]);
            assert_integer(&runtime, &mut ctx, xor, expected, &label);

            let overlap = call(&runtime, &mut ctx, "LOGTEST", &[a, b]);
            let disjoint = call(&runtime, &mut ctx, "ZEROP", &[and]);
            assert_ne!(overlap, disjoint, "{label}");
        }
        let a = integer(&runtime, &mut ctx, left);
        let actual = call(&runtime, &mut ctx, "LOGNOT", &[a]);
        let expected = call(&runtime, &mut ctx, "-", &[Word::fixnum(-1), a]);
        assert_integer(&runtime, &mut ctx, actual, expected, &format!("{left:?}"));
    }
}

#[test]
fn derived_operations_match_their_definitions_on_wide_operands() {
    let (runtime, mut ctx) = setup();
    for (name, combine, complement) in [
        ("LOGNAND", "LOGAND", [false, false]),
        ("LOGNOR", "LOGIOR", [false, false]),
        ("LOGEQV", "LOGXOR", [false, false]),
        ("LOGANDC1", "LOGAND", [true, false]),
        ("LOGANDC2", "LOGAND", [false, true]),
        ("LOGORC1", "LOGIOR", [true, false]),
        ("LOGORC2", "LOGIOR", [false, true]),
    ] {
        let a = integer(&runtime, &mut ctx, (true, TWO_TO_200));
        let b = integer(&runtime, &mut ctx, MIXED_BITS);
        let actual = call(&runtime, &mut ctx, name, &[a, b]);
        let [left, right] = [(a, complement[0]), (b, complement[1])].map(|(word, complement)| {
            if complement {
                call(&runtime, &mut ctx, "LOGNOT", &[word])
            } else {
                word
            }
        });
        let mut expected = call(&runtime, &mut ctx, combine, &[left, right]);
        if complement == [false, false] {
            expected = call(&runtime, &mut ctx, "LOGNOT", &[expected]);
        }
        assert_integer(&runtime, &mut ctx, actual, expected, name);
    }
}

#[test]
fn boole_accepts_wide_operands() {
    let (runtime, mut ctx) = setup();
    let a = integer(&runtime, &mut ctx, (true, TWO_TO_200));
    let b = integer(&runtime, &mut ctx, MIXED_BITS);
    for (opcode, name) in [
        (1, "LOGNOR"),
        (2, "LOGANDC2"),
        (4, "LOGANDC1"),
        (6, "LOGXOR"),
        (7, "LOGNAND"),
        (8, "LOGAND"),
        (9, "LOGEQV"),
        (11, "LOGORC2"),
        (13, "LOGORC1"),
        (14, "LOGIOR"),
    ] {
        let actual = call(&runtime, &mut ctx, "BOOLE", &[Word::fixnum(opcode), a, b]);
        let expected = call(&runtime, &mut ctx, name, &[a, b]);
        assert_integer(&runtime, &mut ctx, actual, expected, name);
    }
    let not_a = call(&runtime, &mut ctx, "LOGNOT", &[a]);
    let not_b = call(&runtime, &mut ctx, "LOGNOT", &[b]);
    for (opcode, expected) in [
        (0, Word::fixnum(0)),
        (3, not_b),
        (5, not_a),
        (10, a),
        (12, b),
        (15, Word::fixnum(-1)),
    ] {
        let actual = call(&runtime, &mut ctx, "BOOLE", &[Word::fixnum(opcode), a, b]);
        assert_integer(
            &runtime,
            &mut ctx,
            actual,
            expected,
            &format!("boole {opcode}"),
        );
    }
    for opcode in [Word::fixnum(16), a] {
        assert_eq!(
            try_call(&runtime, &mut ctx, "BOOLE", &[opcode, a, b]),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn logbitp_reads_any_bit_of_a_wide_integer() {
    let (runtime, mut ctx) = setup();
    let positive = integer(&runtime, &mut ctx, (false, TWO_TO_200));
    let negative = integer(&runtime, &mut ctx, (true, TWO_TO_200));
    let cases: [(Operand, bool, bool); 6] = [
        ((false, &[]), false, false),
        ((false, &[199]), false, false),
        ((false, &[200]), true, true),
        ((false, &[201]), false, true),
        ((false, &[0, 0, 1]), false, true),
        ((false, TWO_TO_200), false, true),
    ];
    for (index, in_positive, in_negative) in cases {
        let index = integer(&runtime, &mut ctx, index);
        for (value, expected) in [(positive, in_positive), (negative, in_negative)] {
            assert_eq!(
                call(&runtime, &mut ctx, "LOGBITP", &[index, value]),
                if expected { Word::TRUE } else { Word::NIL }
            );
        }
    }
    for index in [Word::fixnum(-1), negative] {
        assert_eq!(
            try_call(&runtime, &mut ctx, "LOGBITP", &[index, positive]),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn logcount_and_integer_length_measure_wide_integers() {
    let (runtime, mut ctx) = setup();
    let cases: [(Operand, i64, i64); 8] = [
        ((false, TWO_TO_200), 1, 201),
        ((true, TWO_TO_200), 200, 200),
        ((false, TWO_TO_200_MINUS_ONE), 200, 200),
        ((true, TWO_TO_200_PLUS_ONE), 1, 201),
        ((false, TWO_TO_201_MINUS_ONE), 201, 201),
        ((true, &[0, 0, 0, 0x8000_0000]), 127, 127),
        ((false, &[]), 0, 0),
        ((true, &[1]), 0, 0),
    ];
    for (operand, count, length) in cases {
        let value = integer(&runtime, &mut ctx, operand);
        assert_eq!(
            call(&runtime, &mut ctx, "LOGCOUNT", &[value]),
            Word::fixnum(count),
            "logcount {operand:?}"
        );
        assert_eq!(
            call(&runtime, &mut ctx, "INTEGER-LENGTH", &[value]),
            Word::fixnum(length),
            "integer-length {operand:?}"
        );
    }
}

#[test]
fn bitwise_operations_reject_non_integers() {
    let (runtime, mut ctx) = setup();
    let wide = integer(&runtime, &mut ctx, (false, TWO_TO_200));
    for name in ["LOGAND", "LOGIOR", "LOGXOR", "LOGEQV", "LOGTEST"] {
        assert_eq!(
            try_call(&runtime, &mut ctx, name, &[wide, Word::NIL]),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
}
