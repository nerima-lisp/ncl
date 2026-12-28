//! Hash-table lookup rejects malformed numeric and array keys.

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, allocate,
    array_offset, fix, make_bignum_from_i128, make_complex, make_cons, make_instance, make_ratio,
    make_simple_vector, make_string, number_offset, put, widetag,
};
use ncl_sys::StorageCondition;

fn array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dimensions: &[usize],
    values: &[Word],
    element_type: ArrayElementType,
) -> Result<Word, ObjectError> {
    let storage = make_simple_vector(ctx, runtime, values)?;
    let storage = HeapRootedWord::new(ctx, storage)?;
    let object = allocate(
        ctx,
        runtime,
        widetag::NON_SIMPLE_ARRAY,
        array_offset::DYNAMIC_BASE + dimensions.len() + 4,
    )?;
    put(
        ctx,
        object,
        array_offset::ELEMENT_TYPE,
        element_type.as_word(),
    )?;
    put(ctx, object, array_offset::RANK, fix(dimensions.len())?)?;
    for (index, dimension) in dimensions.iter().enumerate() {
        put(
            ctx,
            object,
            array_offset::DYNAMIC_BASE + index,
            fix(*dimension)?,
        )?;
    }
    let base = array_offset::DYNAMIC_BASE + dimensions.len();
    put(ctx, object, base, Word::fixnum(-1))?;
    put(ctx, object, base + 1, storage.get())?;
    put(ctx, object, base + 2, Word::fixnum(0))?;
    put(ctx, object, base + 3, Word::fixnum(0))?;
    Ok(object)
}

fn nest(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
    depth: usize,
) -> Result<HeapRootedWord, ObjectError> {
    let mut root = HeapRootedWord::new(ctx, value)?;
    for _ in 0..depth {
        let next = make_cons(ctx, runtime, root.get(), Word::NIL)?;
        root = HeapRootedWord::new(ctx, next)?;
    }
    Ok(root)
}

#[test]
fn short_array_storage_and_bad_characters_are_rejected() -> Result<(), ObjectError> {
    for test in [HashTest::Equal, HashTest::Equalp] {
        for element_type in [ArrayElementType::Character, ArrayElementType::Bit] {
            for depth in [0, 65] {
                let runtime = Runtime::new()?;
                let mut ctx = ThreadContext::new();
                ctx.register(&runtime)?;
                let table = HashTable::new(&mut ctx, &runtime, test, Weakness::None)?;
                let table = HeapRootedWord::new(&ctx, table.as_word())?;
                let key = array(&mut ctx, &runtime, &[1], &[], element_type)?;
                let key = nest(&mut ctx, &runtime, key, depth)?;
                assert_eq!(
                    HashTable::from_word(table.get()).get(&mut ctx, key.get()),
                    Err(ObjectError::TypeError)
                );
            }
        }
    }
    for value in [Word::fixnum(1), Word::character(0x11_0000)] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let table = HashTable::new(&mut ctx, &runtime, HashTest::Equal, Weakness::None)?;
        let table = HeapRootedWord::new(&ctx, table.as_word())?;
        let key = array(
            &mut ctx,
            &runtime,
            &[1],
            &[value],
            ArrayElementType::Character,
        )?;
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, key),
            Err(ObjectError::Layout)
        );
    }
    Ok(())
}

#[test]
fn overflowing_array_dimensions_are_rejected_at_each_depth() -> Result<(), ObjectError> {
    let dimension = 1_usize
        .checked_shl(usize::BITS / 2 + 1)
        .ok_or(ObjectError::Layout)?;
    for depth in [0, 65] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
        let table = HeapRootedWord::new(&ctx, table.as_word())?;
        let key = array(
            &mut ctx,
            &runtime,
            &[dimension, dimension],
            &[],
            ArrayElementType::T,
        )?;
        let key = nest(&mut ctx, &runtime, key, depth)?;
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, key.get()),
            Err(ObjectError::Layout)
        );
    }
    Ok(())
}

#[test]
fn truncated_numeric_objects_are_rejected_during_lookup() -> Result<(), ObjectError> {
    for (tag, words) in [
        (widetag::DOUBLE_FLOAT, 0),
        (widetag::RATIO, 0),
        (widetag::RATIO, 1),
        (widetag::COMPLEX, 0),
        (widetag::COMPLEX, 1),
    ] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let table = HashTable::new(&mut ctx, &runtime, HashTest::Eql, Weakness::None)?;
        let table = HeapRootedWord::new(&ctx, table.as_word())?;
        let key = allocate(&mut ctx, &runtime, tag, words)?;
        if words == 1 {
            put(&mut ctx, key, 0, Word::fixnum(1))?;
        }
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, key),
            Err(ObjectError::Storage(StorageCondition::ThreadNotRegistered))
        );
    }
    Ok(())
}

#[test]
fn malformed_numbers_inside_compound_keys_propagate_errors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    let equal_table = HashTable::new(&mut ctx, &runtime, HashTest::Equal, Weakness::None)?;
    let equal_table = HeapRootedWord::new(&ctx, equal_table.as_word())?;
    let bad = make_bignum_from_i128(&mut ctx, &runtime, 123)?.as_word();
    let bad = HeapRootedWord::new(&ctx, bad)?;
    let mut keys = Vec::new();
    let ratio = make_ratio(&mut ctx, &runtime, bad.get(), Word::fixnum(1))?.as_word();
    keys.push(HeapRootedWord::new(&ctx, ratio)?);
    let ratio = make_ratio(&mut ctx, &runtime, Word::fixnum(1), bad.get())?.as_word();
    keys.push(HeapRootedWord::new(&ctx, ratio)?);
    let complex = make_complex(&mut ctx, &runtime, bad.get(), Word::fixnum(1))?.as_word();
    keys.push(HeapRootedWord::new(&ctx, complex)?);
    let complex = make_complex(&mut ctx, &runtime, Word::fixnum(1), bad.get())?.as_word();
    keys.push(HeapRootedWord::new(&ctx, complex)?);
    let cons = make_cons(&mut ctx, &runtime, bad.get(), Word::NIL)?;
    keys.push(HeapRootedWord::new(&ctx, cons)?);
    let cons = make_cons(&mut ctx, &runtime, Word::NIL, bad.get())?;
    keys.push(HeapRootedWord::new(&ctx, cons)?);
    let vector = make_simple_vector(&mut ctx, &runtime, &[bad.get()])?;
    keys.push(HeapRootedWord::new(&ctx, vector)?);
    let name = make_string(
        &mut ctx,
        &runtime,
        &['P', 'A', 'T', 'H', 'N', 'A', 'M', 'E'],
    )?;
    let name = HeapRootedWord::new(&ctx, name)?;
    let class = make_simple_vector(&mut ctx, &runtime, &[name.get()])?;
    let class = HeapRootedWord::new(&ctx, class)?;
    let pathname = make_instance(&mut ctx, &runtime, class.get(), &[bad.get()])?.as_word();
    keys.push(HeapRootedWord::new(&ctx, pathname)?);
    let bit_array = array(
        &mut ctx,
        &runtime,
        &[1],
        &[bad.get()],
        ArrayElementType::Bit,
    )?;
    let bit_array = HeapRootedWord::new(&ctx, bit_array)?;
    let deep_bit_array = nest(&mut ctx, &runtime, bit_array.get(), 65)?;
    put(
        &mut ctx,
        bad.get(),
        number_offset::LIMB_COUNT,
        Word::fixnum(-1),
    )?;
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut ctx, bad.get()),
        Err(ObjectError::Layout)
    );
    for key in keys {
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, key.get()),
            Err(ObjectError::Layout)
        );
    }
    for key in [bit_array.get(), deep_bit_array.get()] {
        assert_eq!(
            HashTable::from_word(equal_table.get()).get(&mut ctx, key),
            Err(ObjectError::Layout)
        );
    }
    Ok(())
}
