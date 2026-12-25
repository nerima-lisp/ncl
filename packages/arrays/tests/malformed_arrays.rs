//! Errors that the array operations report for damaged layouts, impossible
//! sizes, and options that do not fit.

use ncl_arrays::{
    AdjustOptions, ArrayElementType, ArrayOptions, adjust_array, array_row_major_ref, make_array,
    make_filled_vector, vector_pop, vector_push, vector_push_extend,
};
use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, allocate, array_offset, make_simple_vector, put,
    widetag,
};

const DIMENSION: usize = array_offset::DYNAMIC_BASE;
const FILL: usize = DIMENSION + 1;
const STORAGE: usize = DIMENSION + 2;
const OFFSET: usize = DIMENSION + 3;
const FLAGS: usize = DIMENSION + 4;

/// More elements than the test heap can hold.
const OVERSIZED: usize = 1 << 23;

const ADJUSTABLE: ArrayOptions = ArrayOptions {
    element_type: ArrayElementType::T,
    initial_element: Word::NIL,
    adjustable: true,
    fill_pointer: None,
    displaced_to: None,
    displaced_index_offset: 0,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

/// An adjustable vector of two elements, `fill` of them active, whose payload
/// word `slot` was overwritten with `value`.
fn damaged(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    fill: usize,
    slot: usize,
    value: Word,
) -> Result<Word, ObjectError> {
    let options = ArrayOptions {
        fill_pointer: Some(fill),
        ..ADJUSTABLE
    };
    let vector = make_array(ctx, runtime, &[2], options)?;
    put(ctx, vector, slot, value)?;
    Ok(vector)
}

fn displaced(target: Word, offset: usize) -> AdjustOptions<'static> {
    AdjustOptions {
        displaced_to: Some(target),
        displaced_index_offset: offset,
        ..AdjustOptions::default()
    }
}

#[test]
fn a_push_reports_a_damaged_vector() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for (slot, value) in [
        (array_offset::RANK, Word::NIL),
        (array_offset::RANK, Word::fixnum(-1)),
        (array_offset::RANK, Word::fixnum(1000)),
        (DIMENSION, Word::NIL),
        (FILL, Word::NIL),
        (OFFSET, Word::NIL),
        (FLAGS, Word::NIL),
        (array_offset::ELEMENT_TYPE, Word::fixnum(99)),
    ] {
        let vector = damaged(&mut ctx, &runtime, 1, slot, value)?;
        let pushed = vector_push(&mut ctx, vector, Word::fixnum(7));
        assert_eq!(pushed, Err(ObjectError::Layout), "slot {slot}: {value:?}");
        let extended = vector_push_extend(&mut ctx, &runtime, vector, Word::fixnum(7), 1);
        assert_eq!(extended, Err(ObjectError::Layout), "slot {slot}: {value:?}");
    }
    let truncated = allocate(&mut ctx, &runtime, widetag::NON_SIMPLE_ARRAY, 1)?;
    assert_eq!(
        vector_push(&mut ctx, truncated, Word::NIL),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn a_push_past_the_storage_changes_nothing() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = damaged(&mut ctx, &runtime, 2, DIMENSION, Word::fixnum(9))?;
    assert!(vector_push(&mut ctx, vector, Word::fixnum(7)).is_err());
    assert_eq!(ncl_arrays::fill_pointer(&ctx, vector), Ok(2));

    put(&mut ctx, vector, FILL, Word::fixnum(5))?;
    assert!(vector_pop(&mut ctx, vector).is_err());
    assert_eq!(ncl_arrays::fill_pointer(&ctx, vector), Ok(5));
    Ok(())
}

#[test]
fn an_extension_that_cannot_be_made_leaves_the_vector_alone() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element_type = array_offset::ELEMENT_TYPE;
    let options = ArrayOptions {
        fill_pointer: Some(2),
        ..ADJUSTABLE
    };
    let vector = make_array(&mut ctx, &runtime, &[2], options)?;
    let overflow = vector_push_extend(&mut ctx, &runtime, vector, Word::NIL, usize::MAX);
    assert_eq!(overflow, Err(ObjectError::Layout));
    let exhausted = vector_push_extend(&mut ctx, &runtime, vector, Word::NIL, OVERSIZED);
    assert!(matches!(exhausted, Err(ObjectError::Storage(_))));
    assert_eq!(ncl_object::array_dimensions(&ctx, vector), Ok(vec![2]));
    assert_eq!(ncl_arrays::fill_pointer(&ctx, vector), Ok(2));

    put(&mut ctx, vector, element_type, Word::fixnum(99))?;
    let unknown = vector_push_extend(&mut ctx, &runtime, vector, Word::NIL, 1);
    assert_eq!(unknown, Err(ObjectError::Layout));

    let plain = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    assert_eq!(vector_pop(&mut ctx, plain), Err(ObjectError::TypeError));
    Ok(())
}

#[test]
fn a_push_onto_a_matrix_is_a_type_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let matrix = make_array(&mut ctx, &runtime, &[1, 1], ADJUSTABLE)?;
    let flags = array_offset::FLAG_ADJUSTABLE | array_offset::FLAG_HAS_FILL_POINTER;
    let flags = i64::try_from(flags).map_err(|_| ObjectError::Layout)?;
    put(&mut ctx, matrix, FILL + 1, Word::fixnum(0))?;
    put(&mut ctx, matrix, FLAGS + 1, Word::fixnum(flags))?;
    assert_eq!(vector_push(&mut ctx, matrix, Word::NIL), Ok(None));
    assert_eq!(
        vector_push_extend(&mut ctx, &runtime, matrix, Word::NIL, 1),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn adjust_array_reports_a_damaged_array() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for (slot, value) in [
        (array_offset::ELEMENT_TYPE, Word::fixnum(99)),
        (DIMENSION, Word::NIL),
        (FILL, Word::NIL),
        (FLAGS, Word::NIL),
        (STORAGE, Word::NIL),
        (DIMENSION, Word::fixnum(9)),
    ] {
        let vector = damaged(&mut ctx, &runtime, 1, slot, value)?;
        let adjusted = adjust_array(&mut ctx, &runtime, vector, &[9], AdjustOptions::default());
        assert!(adjusted.is_err(), "slot {slot}: {value:?}");
    }
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], ADJUSTABLE)?;
    put(&mut ctx, matrix, DIMENSION, Word::fixnum(9))?;
    let adjusted = adjust_array(
        &mut ctx,
        &runtime,
        matrix,
        &[9, 2],
        AdjustOptions::default(),
    );
    assert!(adjusted.is_err());
    Ok(())
}

#[test]
fn adjust_array_reports_a_damaged_target() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = make_array(&mut ctx, &runtime, &[2], ADJUSTABLE)?;
    for (slot, value) in [
        (array_offset::ELEMENT_TYPE, Word::fixnum(99)),
        (DIMENSION, Word::NIL),
        (FLAGS, Word::NIL),
    ] {
        let target = damaged(&mut ctx, &runtime, 1, slot, value)?;
        let adjusted = adjust_array(&mut ctx, &runtime, vector, &[1], displaced(target, 0));
        assert_eq!(adjusted, Err(ObjectError::Layout), "slot {slot}: {value:?}");
    }
    let huge = make_array(&mut ctx, &runtime, &[1, 1], ADJUSTABLE)?;
    for slot in [DIMENSION, DIMENSION + 1] {
        put(&mut ctx, huge, slot, Word::fixnum(1 << 60))?;
    }
    for (target, offset) in [(huge, 0), (vector, usize::MAX)] {
        assert_eq!(
            adjust_array(&mut ctx, &runtime, vector, &[1], displaced(target, offset)),
            Err(ObjectError::Layout)
        );
    }
    assert_eq!(
        adjust_array(&mut ctx, &runtime, vector, &[1], displaced(Word::NIL, 0)),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn adjust_array_rejects_impossible_sizes_and_contents() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let none = AdjustOptions::default();
    let adjustable = make_array(&mut ctx, &runtime, &[1], ADJUSTABLE)?;
    let simple = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(3)])?;
    for array in [adjustable, simple] {
        assert!(matches!(
            adjust_array(&mut ctx, &runtime, array, &[OVERSIZED], none),
            Err(ObjectError::Storage(_))
        ));
        assert_eq!(ncl_object::array_dimensions(&ctx, array), Ok(vec![1]));
    }
    assert_eq!(array_row_major_ref(&ctx, simple, 0), Ok(Word::fixnum(3)));

    let matrix = make_array(&mut ctx, &runtime, &[1, 1], ADJUSTABLE)?;
    assert_eq!(
        adjust_array(&mut ctx, &runtime, matrix, &[usize::MAX, 2], none),
        Err(ObjectError::Layout)
    );
    assert_eq!(
        adjust_array(&mut ctx, &runtime, Word::fixnum(1), &[1], none),
        Err(ObjectError::TypeError)
    );

    let bits = make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        1,
        Word::fixnum(0),
    )?;
    let not_a_bit = [Word::fixnum(2)];
    let contents = AdjustOptions {
        contents: Some(&not_a_bit),
        ..none
    };
    assert_eq!(
        adjust_array(&mut ctx, &runtime, bits, &[1], contents),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn a_new_array_that_cannot_be_made_is_reported() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let target = make_simple_vector(&mut ctx, &runtime, &[Word::NIL])?;
    let options = ArrayOptions {
        displaced_to: Some(target),
        ..ADJUSTABLE
    };
    assert!(matches!(
        make_array(&mut ctx, &runtime, &vec![1; OVERSIZED], options),
        Err(ObjectError::Storage(_))
    ));
    for (element_type, length, element, expected) in [
        (
            ArrayElementType::T,
            usize::MAX,
            Word::NIL,
            ObjectError::Layout,
        ),
        (
            ArrayElementType::Bit,
            1,
            Word::fixnum(2),
            ObjectError::TypeError,
        ),
        (
            ArrayElementType::Nil,
            1,
            Word::fixnum(0),
            ObjectError::TypeError,
        ),
        (
            ArrayElementType::Fixnum,
            1,
            Word::fixnum(0),
            ObjectError::Layout,
        ),
    ] {
        assert_eq!(
            make_filled_vector(&mut ctx, &runtime, element_type, length, element),
            Err(expected)
        );
    }
    Ok(())
}
