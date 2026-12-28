use super::{equal, hash_key};
use crate::hash_table::HashTest;
use crate::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, fix, make_cons,
    make_simple_vector, make_specialized_array, make_string, simple_vector_set,
};
use std::collections::HashSet;

fn distinct_hashes(
    test: HashTest,
    build: impl Fn(&mut ThreadContext, &Runtime, usize) -> Result<Word, ObjectError>,
) -> Result<usize, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut hashes = HashSet::new();
    for index in 0..64 {
        let key = build(&mut ctx, &runtime, index)?;
        hashes.insert(hash_key(&ctx, test, key)?);
    }
    Ok(hashes.len())
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, items: &[Word]) -> Result<Word, ObjectError> {
    let mut result = Word::NIL;
    for &item in items.iter().rev() {
        result = make_cons(ctx, runtime, item, result)?;
    }
    Ok(result)
}

#[test]
fn nested_strings_and_vectors_contribute_to_equalp_hashes() -> Result<(), ObjectError> {
    for depth in [1, 4] {
        let count = distinct_hashes(HashTest::Equalp, |ctx, runtime, index| {
            let chars: Vec<char> = format!("abcdefghijklmnop{index:04}").chars().collect();
            let text = make_string(ctx, runtime, &chars)?;
            let mut items = vec![Word::fixnum(1); depth];
            items.push(text);
            list(ctx, runtime, &items)
        })?;
        assert_eq!(count, 64);
    }
    let count = distinct_hashes(HashTest::Equalp, |ctx, runtime, index| {
        let mut value = fix(index + 2)?;
        for _ in 0..5 {
            value = make_simple_vector(ctx, runtime, &[value])?;
        }
        Ok(value)
    })?;
    assert_eq!(count, 64);
    Ok(())
}

#[test]
fn repeated_string_and_bit_vector_halves_contribute_to_hashes() -> Result<(), ObjectError> {
    let strings = distinct_hashes(HashTest::Equalp, |ctx, runtime, index| {
        let half = format!("{index:064}");
        let chars: Vec<char> = format!("{half}{half}").chars().collect();
        make_string(ctx, runtime, &chars)
    })?;
    assert_eq!(strings, 64);
    for test in [HashTest::Equal, HashTest::Equalp] {
        let count = distinct_hashes(test, |ctx, runtime, index| {
            let bits: Vec<Word> = (0..128)
                .map(|p| Word::fixnum(i64::from(p % 64 < 6 && (index >> (p % 64)) & 1 != 0)))
                .collect();
            make_specialized_array(ctx, runtime, ArrayElementType::Bit, &bits)
        })?;
        assert_eq!(count, 64);
    }
    Ok(())
}

#[test]
fn list_rotation_changes_equalp_hashes() -> Result<(), ObjectError> {
    let count = distinct_hashes(HashTest::Equalp, |ctx, runtime, index| {
        let mut items: Vec<Word> = (0..64).map(Word::fixnum).collect();
        items.rotate_left(index);
        list(ctx, runtime, &items)
    })?;
    assert_eq!(count, 64);
    Ok(())
}

#[test]
fn deeply_nested_equal_arrays_have_identical_hashes() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let chars: Vec<char> = "abcdefghijklmnopQRST".chars().collect();
    let mut text = make_string(&mut ctx, &runtime, &chars)?;
    let elements: Vec<Word> = chars
        .iter()
        .map(|c| Word::character(u32::from(*c)))
        .collect();
    let mut vector = make_simple_vector(&mut ctx, &runtime, &elements)?;
    for _ in 0..65 {
        text = make_simple_vector(&mut ctx, &runtime, &[text])?;
        vector = make_simple_vector(&mut ctx, &runtime, &[vector])?;
    }
    assert!(equal(&ctx, HashTest::Equalp, text, vector)?);
    assert_eq!(
        hash_key(&ctx, HashTest::Equalp, text)?,
        hash_key(&ctx, HashTest::Equalp, vector)?
    );
    Ok(())
}

#[test]
fn strings_and_bit_vectors_at_the_depth_limit_use_all_elements() -> Result<(), ObjectError> {
    for test in [HashTest::Equal, HashTest::Equalp] {
        for bits in [false, true] {
            let count = distinct_hashes(test, |ctx, runtime, index| {
                let mut value = if bits {
                    let elements: Vec<Word> = (0..128)
                        .map(|p| {
                            Word::fixnum(i64::from(p % 64 < 6 && (index >> (p % 64)) & 1 != 0))
                        })
                        .collect();
                    make_specialized_array(ctx, runtime, ArrayElementType::Bit, &elements)?
                } else {
                    let chars: Vec<char> = format!("abcdefghijklmnop{index:04}").chars().collect();
                    make_string(ctx, runtime, &chars)?
                };
                for _ in 0..65 {
                    value = make_cons(ctx, runtime, value, Word::NIL)?;
                }
                Ok(value)
            })?;
            assert_eq!(count, 64);
        }
    }
    Ok(())
}

#[test]
fn equivalent_cycles_with_different_sharing_have_equal_hashes() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let single = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let first = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let second = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    simple_vector_set(&mut ctx, single, 0, single)?;
    simple_vector_set(&mut ctx, first, 0, second)?;
    simple_vector_set(&mut ctx, second, 0, first)?;
    assert!(equal(&ctx, HashTest::Equalp, single, first)?);
    assert_eq!(
        hash_key(&ctx, HashTest::Equalp, single)?,
        hash_key(&ctx, HashTest::Equalp, first)?
    );
    Ok(())
}

#[test]
fn deep_list_hashes_preserve_atomic_values_and_shared_vector_identity() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(7)])?;
    let vector = HeapRootedWord::new(&ctx, vector)?;
    for (test, left, right) in [
        (HashTest::Equal, vector.get(), vector.get()),
        (
            HashTest::Equalp,
            Word::character(u32::from('A')),
            Word::character(u32::from('a')),
        ),
        (HashTest::Equalp, Word::fixnum(7), Word::fixnum(7)),
    ] {
        let (mut left, mut right) = (
            HeapRootedWord::new(&ctx, left)?,
            HeapRootedWord::new(&ctx, right)?,
        );
        for _ in 0..65 {
            let next = make_cons(&mut ctx, &runtime, left.get(), Word::NIL)?;
            left = HeapRootedWord::new(&ctx, next)?;
            let next = make_cons(&mut ctx, &runtime, right.get(), Word::NIL)?;
            right = HeapRootedWord::new(&ctx, next)?;
        }
        assert!(equal(&ctx, test, left.get(), right.get())?);
        assert_eq!(
            hash_key(&ctx, test, left.get())?,
            hash_key(&ctx, test, right.get())?
        );
    }
    Ok(())
}
