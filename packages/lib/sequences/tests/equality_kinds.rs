//! Tests for EQUAL on numbers and EQUALP on hash tables.

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word,
    make_bignum_from_limbs, make_complex, make_double, make_ratio, make_string,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn holds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    left: &HeapRootedWord,
    right: &HeapRootedWord,
) -> Result<bool, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    Ok(runtime.call_builtin(ctx, function, &[left.get(), right.get()])? != Word::NIL)
}

fn table(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    test: HashTest,
    entries: &[(i64, &str)],
) -> Result<HeapRootedWord, ObjectError> {
    let table = HashTable::new(ctx, runtime, test, Weakness::None)?;
    let root = HeapRootedWord::new(ctx, table.as_word())?;
    for (key, text) in entries {
        let value = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
        HashTable::from_word(root.get()).insert(ctx, runtime, Word::fixnum(*key), value)?;
    }
    Ok(root)
}

#[test]
fn equalp_compares_the_test_count_and_values_of_hash_tables() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let entries = [(1, "a"), (2, "b")];
    let left = table(&mut ctx, &runtime, HashTest::Eql, &entries)?;
    for (name, test, entries, expected) in [
        (
            "same entries",
            HashTest::Eql,
            vec![(1, "a"), (2, "b")],
            true,
        ),
        (
            "another order",
            HashTest::Eql,
            vec![(2, "b"), (1, "a")],
            true,
        ),
        (
            "EQUALP values",
            HashTest::Eql,
            vec![(1, "A"), (2, "B")],
            true,
        ),
        (
            "another value",
            HashTest::Eql,
            vec![(1, "a"), (2, "c")],
            false,
        ),
        (
            "another key",
            HashTest::Eql,
            vec![(1, "a"), (3, "b")],
            false,
        ),
        ("another count", HashTest::Eql, vec![(1, "a")], false),
        (
            "another test",
            HashTest::Equal,
            vec![(1, "a"), (2, "b")],
            false,
        ),
    ] {
        let right = table(&mut ctx, &runtime, test, &entries)?;
        assert_eq!(
            holds(&mut ctx, &runtime, "EQUALP", &left, &right)?,
            expected,
            "{name}"
        );
        assert_eq!(
            holds(&mut ctx, &runtime, "EQUALP", &right, &left)?,
            expected,
            "{name}"
        );
        assert!(
            !holds(&mut ctx, &runtime, "EQUAL", &left, &right)?,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn equal_compares_numbers_by_type_and_value() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let ctx = &mut ctx;
    let bignum = |ctx: &mut ThreadContext, negative, low| {
        let number = make_bignum_from_limbs(ctx, &runtime, negative, &[low, 0, 1])?;
        HeapRootedWord::new(ctx, number.into())
    };
    let first = bignum(ctx, false, 1)?;
    let same = bignum(ctx, false, 1)?;
    let larger = bignum(ctx, false, 2)?;
    let negative = bignum(ctx, true, 1)?;
    let double = |ctx: &mut ThreadContext, value| {
        let number = make_double(ctx, &runtime, value)?;
        HeapRootedWord::new(ctx, number.into())
    };
    let half = double(ctx, 0.5)?;
    let same_half = double(ctx, 0.5)?;
    let zero = double(ctx, 0.0)?;
    let negative_zero = double(ctx, -0.0)?;
    let one_float = double(ctx, 1.0)?;
    let ratio = |ctx: &mut ThreadContext, denominator: &HeapRootedWord| {
        let number = make_ratio(ctx, &runtime, Word::fixnum(1), denominator.get())?;
        HeapRootedWord::new(ctx, number.into())
    };
    let first_ratio = ratio(ctx, &first)?;
    let same_ratio = ratio(ctx, &same)?;
    let other_ratio = ratio(ctx, &larger)?;
    let complex = |ctx: &mut ThreadContext, real: &HeapRootedWord, imag: &HeapRootedWord| {
        let number = make_complex(ctx, &runtime, real.get(), imag.get())?;
        HeapRootedWord::new(ctx, number.into())
    };
    let first_complex = complex(ctx, &first, &half)?;
    let same_complex = complex(ctx, &same, &same_half)?;
    let other_real = complex(ctx, &larger, &half)?;
    let other_imaginary = complex(ctx, &first, &zero)?;
    let one = HeapRootedWord::new(ctx, Word::fixnum(1))?;
    for (name, left, right, expected) in [
        ("same bignums", &first, &same, true),
        ("bignums", &first, &larger, false),
        ("bignum signs", &first, &negative, false),
        ("same doubles", &half, &same_half, true),
        ("doubles", &half, &one_float, false),
        ("zero signs", &zero, &negative_zero, false),
        ("same ratios", &first_ratio, &same_ratio, true),
        ("ratios", &first_ratio, &other_ratio, false),
        ("same complexes", &first_complex, &same_complex, true),
        ("real parts", &first_complex, &other_real, false),
        ("imaginary parts", &first_complex, &other_imaginary, false),
        ("integer and double", &one, &one_float, false),
    ] {
        assert_eq!(
            holds(ctx, &runtime, "EQUAL", left, right)?,
            expected,
            "{name}"
        );
        assert_eq!(
            holds(ctx, &runtime, "EQUAL", right, left)?,
            expected,
            "{name}"
        );
    }
    Ok(())
}
