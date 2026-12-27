use super::{equal, hash_key, string_equal, string_hash};
use crate::hash_table::HashTest;
use crate::{
    ArrayElementType, ObjectError, Runtime, ThreadContext, allocate, array_offset,
    make_bignum_from_i128, make_complex, make_cons, make_double, make_ratio, make_simple_vector,
    make_specialized_array, make_string, put, simple_vector_set, widetag,
};
use ncl_sys::Word;

#[test]
fn equalp_hash_uses_the_tail_of_a_top_level_vector() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut elements = [Word::fixnum(1); 32];
    let left = make_simple_vector(&mut ctx, &runtime, &elements)?;
    elements[31] = Word::fixnum(2);
    let right = make_simple_vector(&mut ctx, &runtime, &elements)?;
    assert_ne!(
        hash_key(&ctx, HashTest::Equalp, left)?,
        hash_key(&ctx, HashTest::Equalp, right)?
    );
    Ok(())
}

#[test]
fn equalp_hash_distinguishes_many_large_vector_tails() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut hashes = std::collections::HashSet::new();
    let mut elements = [Word::fixnum(1); 256];
    for tail in 0..128 {
        elements[255] = Word::fixnum(tail);
        let vector = make_simple_vector(&mut ctx, &runtime, &elements)?;
        assert!(hashes.insert(hash_key(&ctx, HashTest::Equalp, vector)?));
    }
    Ok(())
}

#[test]
fn equal_arrays_have_identical_hashes() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let text = make_string(&mut ctx, &runtime, &['A'])?;
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::character(u32::from('a'))])?;
    let storage = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::character(u32::from('A')), Word::NIL],
    )?;
    let filled = allocate(
        &mut ctx,
        &runtime,
        widetag::NON_SIMPLE_ARRAY,
        array_offset::DYNAMIC_BASE + 5,
    )?;
    for (slot, value) in [
        (array_offset::ELEMENT_TYPE, ArrayElementType::T.as_word()),
        (array_offset::RANK, Word::fixnum(1)),
        (array_offset::DYNAMIC_BASE, Word::fixnum(2)),
        (array_offset::DYNAMIC_BASE + 1, Word::fixnum(1)),
        (array_offset::DYNAMIC_BASE + 2, storage),
        (array_offset::DYNAMIC_BASE + 3, Word::fixnum(0)),
        (array_offset::DYNAMIC_BASE + 4, Word::fixnum(2)),
    ] {
        put(&mut ctx, filled, slot, value)?;
    }
    let expected = hash_key(&ctx, HashTest::Equalp, text)?;
    assert_eq!(hash_key(&ctx, HashTest::Equalp, vector)?, expected);
    assert_eq!(hash_key(&ctx, HashTest::Equalp, filled)?, expected);
    put(
        &mut ctx,
        filled,
        array_offset::ELEMENT_TYPE,
        ArrayElementType::Character.as_word(),
    )?;
    assert_eq!(
        hash_key(&ctx, HashTest::Equal, text)?,
        hash_key(&ctx, HashTest::Equal, filled)?
    );
    let bit = [Word::fixnum(1), Word::fixnum(0)];
    let packed = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &bit)?;
    let general = make_simple_vector(&mut ctx, &runtime, &bit)?;
    assert_eq!(
        hash_key(&ctx, HashTest::Equalp, packed)?,
        hash_key(&ctx, HashTest::Equalp, general)?
    );
    simple_vector_set(&mut ctx, storage, 0, bit[0])?;
    simple_vector_set(&mut ctx, storage, 1, bit[1])?;
    put(
        &mut ctx,
        filled,
        array_offset::ELEMENT_TYPE,
        ArrayElementType::Bit.as_word(),
    )?;
    put(
        &mut ctx,
        filled,
        array_offset::DYNAMIC_BASE + 1,
        Word::fixnum(2),
    )?;
    assert_eq!(
        hash_key(&ctx, HashTest::Equal, packed)?,
        hash_key(&ctx, HashTest::Equal, filled)?
    );
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .map_err(ObjectError::Storage)?;
    assert!(equal(&ctx, HashTest::Equalp, packed, general)?);
    assert_eq!(
        hash_key(&ctx, HashTest::Equalp, packed)?,
        hash_key(&ctx, HashTest::Equalp, general)?
    );
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .map_err(ObjectError::Storage)?;
    Ok(())
}

#[test]
#[expect(
    clippy::unwrap_used,
    reason = "The test unwraps successful setup calls to assert string equality behavior."
)]
fn string_equal_compares_content_against_a_lisp_string() {
    let runtime = Runtime::new().unwrap();
    let mut context = ThreadContext::new();
    context.register(&runtime).unwrap();
    let word = make_string(&mut context, &runtime, &['A', 'B', 'C']).unwrap();

    assert!(!string_equal(&context, Word::fixnum(1), "1"));
    assert!(!string_equal(&context, word, "AB"));
    assert!(!string_equal(&context, word, "ABD"));
    assert!(string_equal(&context, word, "ABC"));
    assert_eq!(
        hash_key(&context, HashTest::Equal, word),
        Ok(string_hash("ABC"))
    );
}

#[test]
#[expect(
    clippy::unwrap_used,
    reason = "The test unwraps successful equality operations to assert their values."
)]
fn equality_and_hashing_cover_strings_and_numbers() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut context = ThreadContext::new();
    context
        .register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let left_string = make_string(&mut context, &runtime, &['a', 'b']).unwrap_or(Word::NIL);
    let right_string = make_string(&mut context, &runtime, &['A', 'B']).unwrap_or(Word::NIL);
    assert!(!equal(&context, HashTest::Equal, left_string, right_string).unwrap());
    assert!(equal(&context, HashTest::Equalp, left_string, right_string).unwrap());
    assert!(!equal(&context, HashTest::Equalp, left_string, Word::NIL).unwrap());
    let bignum = make_bignum_from_i128(&mut context, &runtime, 1_234_567_890_123)
        .map_or(Word::NIL, Into::into);
    let same_bignum = make_bignum_from_i128(&mut context, &runtime, 1_234_567_890_123)
        .map_or(Word::NIL, Into::into);
    let double = make_double(&mut context, &runtime, 2.5).map_or(Word::NIL, Into::into);
    let same_double = make_double(&mut context, &runtime, 2.5).map_or(Word::NIL, Into::into);
    let ratio = make_ratio(&mut context, &runtime, bignum, double).map_or(Word::NIL, Into::into);
    let same_ratio =
        make_ratio(&mut context, &runtime, same_bignum, same_double).map_or(Word::NIL, Into::into);
    let complex = make_complex(&mut context, &runtime, ratio, bignum).map_or(Word::NIL, Into::into);
    let same_complex =
        make_complex(&mut context, &runtime, same_ratio, same_bignum).map_or(Word::NIL, Into::into);
    for (left, right) in [
        (bignum, same_bignum),
        (double, same_double),
        (ratio, same_ratio),
        (complex, same_complex),
    ] {
        assert!(equal(&context, HashTest::Eql, left, right).unwrap());
        assert_eq!(
            hash_key(&context, HashTest::Eql, left),
            hash_key(&context, HashTest::Eql, right)
        );
    }
    assert!(equal(&context, HashTest::Equal, ratio, same_ratio).unwrap());
    assert!(equal(&context, HashTest::Equalp, complex, same_complex).unwrap());
    assert_eq!(
        hash_key(&context, HashTest::Equal, complex),
        hash_key(&context, HashTest::Equal, same_complex)
    );

    let left_cons = make_cons(&mut context, &runtime, left_string, ratio).unwrap_or(Word::NIL);
    let right_cons =
        make_cons(&mut context, &runtime, right_string, same_ratio).unwrap_or(Word::NIL);
    assert!(equal(&context, HashTest::Equalp, left_cons, right_cons).unwrap());
    assert_eq!(
        hash_key(&context, HashTest::Equalp, left_cons),
        hash_key(&context, HashTest::Equalp, right_cons)
    );
    assert_eq!(
        hash_key(&context, HashTest::Eq, Word::fixnum(4)),
        Ok(crate::hash_table::sxhash(Word::fixnum(4)))
    );
}
