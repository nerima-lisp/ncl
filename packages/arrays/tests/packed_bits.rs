//! Simple bit vectors that keep several bits in one payload word.

use ncl_arrays::{
    AdjustOptions, ArrayElementType, ArrayOptions, adjust_array, array_dimensions,
    array_row_major_ref, array_row_major_set, make_array, make_filled_vector, vector_push_extend,
};
use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, make_specialized_array, specialized_array_offset,
    widetag, with_root, with_rooted_slice,
};

const LENGTHS: [usize; 8] = [0, 1, 31, 32, 33, 63, 64, 65];

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    Ok((runtime, ctx))
}

fn pattern(length: usize) -> Vec<bool> {
    (0..length)
        .map(|index| index.is_multiple_of(3) || index % 32 == 31)
        .collect()
}

fn words(bits: &[bool]) -> Vec<Word> {
    bits.iter()
        .map(|bit| Word::fixnum(i64::from(*bit)))
        .collect()
}

fn elements(ctx: &ThreadContext, vector: Word) -> Result<Vec<Word>, ObjectError> {
    let length = array_dimensions(ctx, vector)?.into_iter().product();
    (0..length)
        .map(|index| array_row_major_ref(ctx, vector, index))
        .collect()
}

/// The payload words, whose unused bits must be zero.
fn payload(ctx: &ThreadContext, vector: Word, length: usize) -> Result<Vec<Word>, ObjectError> {
    let first = specialized_array_offset::DATA;
    let end = first + length.div_ceil(ArrayElementType::BITS_PER_WORD);
    let past = ctx.read_object_words(vector, widetag::SPECIALIZED_ARRAY, first..end + 1);
    assert_eq!(past, Err(ObjectError::Layout));
    ctx.read_object_words(vector, widetag::SPECIALIZED_ARRAY, first..end)
}

#[test]
fn every_length_keeps_its_bits_and_zeroes_the_rest() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for length in LENGTHS {
        let bits = pattern(length);
        let copied =
            make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &words(&bits))?;
        assert_eq!(elements(&ctx, copied)?, words(&bits), "length {length}");

        let zeros = make_filled_vector(
            &mut ctx,
            &runtime,
            ArrayElementType::Bit,
            length,
            Word::fixnum(0),
        )?;
        let ones = make_filled_vector(
            &mut ctx,
            &runtime,
            ArrayElementType::Bit,
            length,
            Word::fixnum(1),
        )?;
        assert_eq!(elements(&ctx, ones)?, words(&vec![true; length]));
        for (index, bit) in words(&bits).into_iter().enumerate() {
            array_row_major_set(&mut ctx, zeros, index, bit)?;
            array_row_major_set(&mut ctx, ones, index, bit)?;
        }
        let expected = payload(&ctx, copied, length)?;
        assert_eq!(payload(&ctx, zeros, length)?, expected, "length {length}");
        assert_eq!(payload(&ctx, ones, length)?, expected, "length {length}");
    }
    Ok(())
}

#[test]
fn a_bit_vector_rejects_other_values_and_indices() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        33,
        Word::fixnum(1),
    )?;
    for value in [Word::fixnum(2), Word::fixnum(-1), Word::NIL] {
        assert_eq!(
            array_row_major_set(&mut ctx, vector, 0, value),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &[value]),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            ArrayElementType::Bit.encode(&[value]),
            Err(ObjectError::TypeError)
        );
    }
    // Index 40 falls inside the second payload word but past the last bit.
    for index in [33, 40, 64] {
        assert_eq!(
            array_row_major_ref(&ctx, vector, index),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            array_row_major_set(&mut ctx, vector, index, Word::fixnum(0)),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(elements(&ctx, vector)?, words(&[true; 33]));
    Ok(())
}

#[test]
fn adjusting_a_bit_vector_keeps_the_common_prefix() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bits = pattern(40);
    let vector = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &words(&bits))?;
    for length in LENGTHS {
        let adjusted = adjust_array(
            &mut ctx,
            &runtime,
            vector,
            &[length],
            AdjustOptions {
                initial_element: Some(Word::fixnum(1)),
                ..AdjustOptions::default()
            },
        )?;
        let expected: Vec<bool> = (0..length)
            .map(|index| bits.get(index).copied().unwrap_or(true))
            .collect();
        assert_eq!(elements(&ctx, adjusted)?, words(&expected));
    }
    Ok(())
}

#[test]
fn pushed_elements_survive_growth_under_gc_stress() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    for (element_type, value) in [
        (ArrayElementType::Bit, Word::fixnum(1)),
        (ArrayElementType::Character, Word::character(u32::from('x'))),
        (ArrayElementType::T, Word::NIL),
    ] {
        let mut vector = make_array(
            &mut ctx,
            &runtime,
            &[1],
            ArrayOptions {
                element_type,
                initial_element: element_type.default_initial_element(),
                adjustable: true,
                fill_pointer: Some(0),
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?;
        with_root(&mut ctx, &mut vector, |ctx, vector| {
            for index in 0..40 {
                let value = if element_type == ArrayElementType::T {
                    ncl_object::make_string(ctx, &runtime, &['s'])?
                } else {
                    value
                };
                let (pushed, same) = vector_push_extend(ctx, &runtime, *vector, value, 1)?;
                assert_eq!((pushed, same), (index, *vector));
            }
            assert_eq!(ncl_arrays::fill_pointer(ctx, *vector), Ok(40));
            for index in 0..40 {
                let stored = array_row_major_ref(ctx, *vector, index)?;
                if element_type == ArrayElementType::T {
                    assert_eq!(ncl_object::string_ref(ctx, stored, 0), Ok('s'));
                } else {
                    assert_eq!(stored, value);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_push_through_displacement_writes_the_shared_storage() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let options = ArrayOptions {
        element_type: ArrayElementType::Bit,
        initial_element: Word::fixnum(0),
        adjustable: true,
        fill_pointer: None,
        displaced_to: None,
        displaced_index_offset: 0,
    };
    let base = make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        40,
        Word::fixnum(0),
    )?;
    let view = make_array(
        &mut ctx,
        &runtime,
        &[2],
        ArrayOptions {
            fill_pointer: Some(0),
            displaced_to: Some(base),
            displaced_index_offset: 31,
            ..options
        },
    )?;
    for expected in [Some(0), Some(1), None] {
        assert_eq!(
            ncl_arrays::vector_push(&mut ctx, view, Word::fixnum(1)),
            Ok(expected)
        );
    }
    let set: Vec<bool> = (0..40).map(|index| index == 31 || index == 32).collect();
    assert_eq!(elements(&ctx, base)?, words(&set));

    let plain = make_array(&mut ctx, &runtime, &[2], options)?;
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], options)?;
    let point = make_array(&mut ctx, &runtime, &[], options)?;
    for array in [plain, matrix, point, base, Word::NIL] {
        assert_eq!(
            ncl_arrays::vector_push(&mut ctx, array, Word::fixnum(1)),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn allocation_under_gc_stress_keeps_boxed_elements() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let mut bignum = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1 << 70)?.as_word();
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    with_root(&mut ctx, &mut bignum, |ctx, bignum| {
        let integers = [Word::fixnum(1), *bignum];
        let array = make_specialized_array(ctx, &runtime, ArrayElementType::Unsigned, &integers)?;
        with_rooted_slice(ctx, &[array], |ctx, rooted| {
            let bits =
                make_specialized_array(ctx, &runtime, ArrayElementType::Bit, &words(&pattern(65)))?;
            assert_eq!(elements(ctx, bits)?, words(&pattern(65)));
            for array in rooted {
                assert_eq!(array_row_major_ref(ctx, *array, 1), Ok(*bignum));
            }
            Ok(())
        })
    })
}
