//! EQUALP hash-table keys across array representations.

use ncl_object::hash_table::{HashTable, HashTest, Weakness};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, allocate,
    array_offset, fix, make_cons, make_simple_vector, make_specialized_array, make_string, put,
    rplaca, rplacd, simple_vector_set, widetag,
};

#[test]
fn long_equalp_list_keys_can_be_found() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    let mut left = HeapRootedWord::new(&ctx, Word::NIL)?;
    let mut right = HeapRootedWord::new(&ctx, Word::NIL)?;
    for _ in 0..4096 {
        let next = make_cons(&mut ctx, &runtime, Word::fixnum(1), left.get())?;
        left = HeapRootedWord::new(&ctx, next)?;
        let next = make_cons(&mut ctx, &runtime, Word::fixnum(1), right.get())?;
        right = HeapRootedWord::new(&ctx, next)?;
    }
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, left.get(), Word::fixnum(42))?;
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut ctx, right.get())?,
        Some(Word::fixnum(42))
    );
    Ok(())
}

#[test]
fn long_equalp_vector_keys_with_different_tails_can_be_found() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    let mut elements = [Word::fixnum(1); 32];
    let left = make_simple_vector(&mut ctx, &runtime, &elements)?;
    let left = HeapRootedWord::new(&ctx, left)?;
    elements[31] = Word::fixnum(2);
    let right = make_simple_vector(&mut ctx, &runtime, &elements)?;
    let right = HeapRootedWord::new(&ctx, right)?;
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, left.get(), Word::fixnum(10))?;
    HashTable::from_word(table.get()).insert(&mut ctx, &runtime, right.get(), Word::fixnum(20))?;
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut ctx, left.get())?,
        Some(Word::fixnum(10))
    );
    assert_eq!(
        HashTable::from_word(table.get()).get(&mut ctx, right.get())?,
        Some(Word::fixnum(20))
    );
    Ok(())
}

#[test]
fn many_large_equalp_vector_keys_with_different_tails_can_be_found() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    let table = HeapRootedWord::new(&ctx, table.as_word())?;
    let mut elements = [Word::fixnum(1); 256];
    for tail in 0..128 {
        elements[255] = Word::fixnum(tail);
        let key = make_simple_vector(&mut ctx, &runtime, &elements)?;
        HashTable::from_word(table.get()).insert(&mut ctx, &runtime, key, Word::fixnum(tail))?;
    }
    for tail in 0..128 {
        elements[255] = Word::fixnum(tail);
        let key = make_simple_vector(&mut ctx, &runtime, &elements)?;
        assert_eq!(
            HashTable::from_word(table.get()).get(&mut ctx, key)?,
            Some(Word::fixnum(tail))
        );
    }
    Ok(())
}

fn array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dims: &[usize],
    fill: Option<usize>,
    values: &[Word],
    element_type: ArrayElementType,
) -> Result<Word, ObjectError> {
    let storage = make_simple_vector(ctx, runtime, values)?;
    let storage = HeapRootedWord::new(ctx, storage)?;
    let array = allocate(
        ctx,
        runtime,
        widetag::NON_SIMPLE_ARRAY,
        array_offset::DYNAMIC_BASE + dims.len() + 4,
    )?;
    put(
        ctx,
        array,
        array_offset::ELEMENT_TYPE,
        element_type.as_word(),
    )?;
    put(ctx, array, array_offset::RANK, fix(dims.len())?)?;
    for (index, dim) in dims.iter().enumerate() {
        put(ctx, array, array_offset::DYNAMIC_BASE + index, fix(*dim)?)?;
    }
    let base = array_offset::DYNAMIC_BASE + dims.len();
    put(ctx, array, base, fill.map_or(Ok(Word::fixnum(-1)), fix)?)?;
    put(ctx, array, base + 1, storage.get())?;
    put(ctx, array, base + 2, Word::fixnum(0))?;
    put(
        ctx,
        array,
        base + 3,
        Word::fixnum(if fill.is_some() { 2 } else { 0 }),
    )?;
    Ok(array)
}

fn lookup(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    test: HashTest,
    left: Word,
    right: Word,
) -> Result<bool, ObjectError> {
    let table = HashTable::new(ctx, runtime, test, Weakness::None)?;
    table.insert(ctx, runtime, left, Word::fixnum(42))?;
    Ok(table.get(ctx, right)? == Some(Word::fixnum(42)))
}

#[test]
fn malformed_arrays_at_hash_depth_limit_are_rejected() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    for value in [Word::fixnum(1), Word::character(0x11_0000)] {
        let key = array(
            &mut ctx,
            &runtime,
            &[1],
            None,
            &[value],
            ArrayElementType::Character,
        )?;
        let mut key = HeapRootedWord::new(&ctx, key)?;
        for _ in 0..65 {
            let next = make_cons(&mut ctx, &runtime, key.get(), Word::NIL)?;
            key = HeapRootedWord::new(&ctx, next)?;
        }
        let table = HashTable::new(&mut ctx, &runtime, HashTest::Equal, Weakness::None)?;
        assert!(matches!(
            table.insert(&mut ctx, &runtime, key.get(), Word::NIL),
            Err(ObjectError::Layout)
        ));
    }
    for deep in [false, true] {
        for invalid_fill in [false, true] {
            let key = if invalid_fill {
                array(
                    &mut ctx,
                    &runtime,
                    &[1],
                    Some(2),
                    &[Word::NIL],
                    ArrayElementType::T,
                )?
            } else {
                let cycle = array(
                    &mut ctx,
                    &runtime,
                    &[1],
                    None,
                    &[Word::NIL],
                    ArrayElementType::T,
                )?;
                let base = array_offset::DYNAMIC_BASE + 1;
                put(&mut ctx, cycle, base + 1, cycle)?;
                put(&mut ctx, cycle, base + 3, Word::fixnum(4))?;
                cycle
            };
            let mut key = HeapRootedWord::new(&ctx, key)?;
            if deep {
                for _ in 0..65 {
                    let next = make_cons(&mut ctx, &runtime, key.get(), Word::NIL)?;
                    key = HeapRootedWord::new(&ctx, next)?;
                }
            }
            let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
            assert_eq!(
                table.insert(&mut ctx, &runtime, key.get(), Word::NIL),
                Err(ObjectError::Layout)
            );
        }
    }
    Ok(())
}

#[test]
fn vectors_strings_and_fill_pointers_share_equalp_hashes() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let text = make_string(&mut ctx, &runtime, &['A', 'b'])?;
    let vector = make_simple_vector(
        &mut ctx,
        &runtime,
        &[
            Word::character(u32::from('a')),
            Word::character(u32::from('B')),
        ],
    )?;
    let filled = array(
        &mut ctx,
        &runtime,
        &[3],
        Some(2),
        &[
            Word::character(u32::from('a')),
            Word::character(u32::from('B')),
            Word::NIL,
        ],
        ArrayElementType::T,
    )?;
    let string_view = array(
        &mut ctx,
        &runtime,
        &[3],
        Some(2),
        &[
            Word::character(u32::from('A')),
            Word::character(u32::from('b')),
            Word::character(u32::from('X')),
        ],
        ArrayElementType::Character,
    )?;
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, text, vector)?);
    assert!(lookup(
        &mut ctx,
        &runtime,
        HashTest::Equalp,
        vector,
        filled
    )?);
    assert!(lookup(
        &mut ctx,
        &runtime,
        HashTest::Equal,
        text,
        string_view
    )?);
    for test in [HashTest::Eq, HashTest::Eql, HashTest::Equal] {
        assert!(!lookup(&mut ctx, &runtime, test, text, vector)?);
    }
    Ok(())
}

#[test]
fn bit_vectors_and_multidimensional_shapes() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let bits = [Word::fixnum(1), Word::fixnum(0), Word::fixnum(1)];
    let packed = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &bits)?;
    let general = array(
        &mut ctx,
        &runtime,
        &[4],
        Some(3),
        &[bits[0], bits[1], bits[2], Word::fixnum(0)],
        ArrayElementType::Bit,
    )?;
    assert!(lookup(
        &mut ctx,
        &runtime,
        HashTest::Equalp,
        packed,
        general
    )?);
    assert!(lookup(
        &mut ctx,
        &runtime,
        HashTest::Equal,
        packed,
        general
    )?);
    let a = array(
        &mut ctx,
        &runtime,
        &[1, 3],
        None,
        &bits,
        ArrayElementType::T,
    )?;
    let b = array(
        &mut ctx,
        &runtime,
        &[1, 3],
        None,
        &bits,
        ArrayElementType::T,
    )?;
    let different = array(
        &mut ctx,
        &runtime,
        &[3, 1],
        None,
        &bits,
        ArrayElementType::T,
    )?;
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, a, b)?);
    assert!(!lookup(&mut ctx, &runtime, HashTest::Equalp, a, different)?);
    Ok(())
}

#[test]
fn self_referential_vectors_terminate() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let a = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let b = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    simple_vector_set(&mut ctx, a, 0, a)?;
    simple_vector_set(&mut ctx, b, 0, b)?;
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, a, b)?);
    let left_cons = make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL)?;
    let right_cons = make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL)?;
    rplaca(&mut ctx, left_cons, left_cons)?;
    rplacd(&mut ctx, left_cons, left_cons)?;
    rplaca(&mut ctx, right_cons, right_cons)?;
    rplacd(&mut ctx, right_cons, right_cons)?;
    let left = make_simple_vector(&mut ctx, &runtime, &[left_cons])?;
    let right = make_simple_vector(&mut ctx, &runtime, &[right_cons])?;
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, left, right)?);
    Ok(())
}

#[test]
fn displaced_keys_and_nested_vectors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let storage = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(9), Word::fixnum(1), Word::fixnum(2)],
    )?;
    let displaced = array(
        &mut ctx,
        &runtime,
        &[2],
        None,
        &[Word::NIL; 2],
        ArrayElementType::T,
    )?;
    let base = array_offset::DYNAMIC_BASE + 1;
    put(&mut ctx, displaced, base + 1, storage)?;
    put(&mut ctx, displaced, base + 2, Word::fixnum(1))?;
    put(&mut ctx, displaced, base + 3, Word::fixnum(4))?;
    let simple = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    assert!(lookup(
        &mut ctx,
        &runtime,
        HashTest::Equalp,
        displaced,
        simple
    )?);
    let mut chain = simple;
    for _ in 0..70 {
        let next = array(
            &mut ctx,
            &runtime,
            &[2],
            None,
            &[Word::NIL; 2],
            ArrayElementType::T,
        )?;
        put(&mut ctx, next, base + 1, chain)?;
        put(&mut ctx, next, base + 3, Word::fixnum(4))?;
        chain = next;
    }
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, chain, simple)?);
    let mut left = simple;
    let mut right = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1), Word::fixnum(2)])?;
    for _ in 0..5 {
        left = make_simple_vector(&mut ctx, &runtime, &[left])?;
        right = make_simple_vector(&mut ctx, &runtime, &[right])?;
    }
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, left, right)?);
    let long = [Word::fixnum(3); 17];
    let a = make_simple_vector(&mut ctx, &runtime, &long)?;
    let b = make_simple_vector(&mut ctx, &runtime, &long)?;
    assert!(lookup(&mut ctx, &runtime, HashTest::Equalp, a, b)?);
    Ok(())
}

#[test]
fn malformed_array_metadata_fails_closed() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let invalid_fill = array(
        &mut ctx,
        &runtime,
        &[1],
        Some(2),
        &[Word::NIL],
        ArrayElementType::T,
    )?;
    let table = HashTable::new(&mut ctx, &runtime, HashTest::Equalp, Weakness::None)?;
    assert_eq!(
        table.insert(&mut ctx, &runtime, invalid_fill, Word::TRUE),
        Err(ObjectError::Layout)
    );
    let cycle = array(
        &mut ctx,
        &runtime,
        &[1],
        None,
        &[Word::NIL],
        ArrayElementType::T,
    )?;
    let base = array_offset::DYNAMIC_BASE + 1;
    put(&mut ctx, cycle, base + 1, cycle)?;
    put(&mut ctx, cycle, base + 3, Word::fixnum(4))?;
    assert_eq!(
        table.insert(&mut ctx, &runtime, cycle, Word::TRUE),
        Err(ObjectError::Layout)
    );
    Ok(())
}
