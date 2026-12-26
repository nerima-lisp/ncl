use super::{
    STORAGE, STORAGE_INDEX, header_values, sequence_values, simple_values, specialized_values,
    vector_capacity,
};
use ncl_arrays::{ArrayOptions, make_array, make_filled_vector};
use ncl_object::{
    ArrayElementType, ObjectError, Runtime, Sequence, SimpleVector, StringObject, ThreadContext,
    Word, array_offset, make_simple_vector, make_specialized_array, put, simple_vector_offset,
    specialized_array_offset,
};

type TestResult = Result<(), ObjectError>;

const NUMBERS: [Word; 4] = [
    Word::fixnum(1),
    Word::fixnum(2),
    Word::fixnum(3),
    Word::fixnum(4),
];

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

const fn options(fill_pointer: Option<usize>) -> ArrayOptions {
    ArrayOptions {
        element_type: ArrayElementType::Fixnum,
        initial_element: Word::fixnum(0),
        adjustable: true,
        fill_pointer,
        displaced_to: None,
        displaced_index_offset: 0,
    }
}

/// Make a vector of four elements whose header refers to `storage`.
fn header_over(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    storage: Word,
) -> Result<Word, ObjectError> {
    let header = make_array(ctx, runtime, &[4], options(None))?;
    put(ctx, header, STORAGE, storage)?;
    Ok(header)
}

const fn array(object: Word) -> Sequence {
    Sequence::Array {
        object,
        element_type: ArrayElementType::Fixnum,
    }
}

#[test]
fn a_word_of_another_type_is_refused() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &NUMBERS)?;
    let numbers = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Fixnum, &NUMBERS)?;
    let matrix = make_array(&mut ctx, &runtime, &[2, 2], options(None))?;
    for sequence in [
        Sequence::Vector(SimpleVector::from_word(numbers)),
        Sequence::String(StringObject::from_word(vector)),
        array(Word::NIL),
        array(matrix),
    ] {
        let read = sequence_values(&ctx, sequence);
        assert_eq!(read, Err(ObjectError::TypeError), "{sequence:?}");
    }
    assert_eq!(vector_capacity(&ctx, matrix), Err(ObjectError::TypeError));
    assert!(header_values(&ctx, numbers).is_err());
    assert!(specialized_values(&ctx, vector, 0..1).is_err());
    Ok(())
}

#[test]
fn elements_outside_the_storage_are_refused() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &NUMBERS)?;
    let numbers = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Fixnum, &NUMBERS)?;
    let past_the_end = 2..64;
    let read = simple_values(&ctx, vector, past_the_end.clone());
    assert_eq!(read, Err(ObjectError::Layout));
    let read = specialized_values(&ctx, numbers, past_the_end);
    assert_eq!(read, Err(ObjectError::Layout));
    Ok(())
}

#[test]
fn a_header_that_does_not_fit_its_storage_is_left_to_single_reads() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &NUMBERS)?;
    let numbers = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Fixnum, &NUMBERS)?;
    for storage in [vector, numbers] {
        let header = header_over(&mut ctx, &runtime, storage)?;
        assert_eq!(header_values(&ctx, header), Ok(Some(NUMBERS.to_vec())));
        for first in [1, -1] {
            put(&mut ctx, header, STORAGE_INDEX, Word::fixnum(first))?;
            assert_eq!(header_values(&ctx, header), Ok(None), "from {first}");
        }
    }
    Ok(())
}

#[test]
fn a_damaged_length_is_an_error() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &NUMBERS)?;
    let numbers = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Fixnum, &NUMBERS)?;
    let over_vector = header_over(&mut ctx, &runtime, vector)?;
    let over_numbers = header_over(&mut ctx, &runtime, numbers)?;
    let filled = make_array(&mut ctx, &runtime, &[4], options(Some(2)))?;
    for (object, slot) in [
        (vector, simple_vector_offset::LENGTH),
        (numbers, specialized_array_offset::LENGTH),
        (filled, array_offset::DYNAMIC_BASE + 1),
    ] {
        put(&mut ctx, object, slot, Word::NIL)?;
    }
    for object in [over_vector, over_numbers, numbers, filled] {
        let read = sequence_values(&ctx, array(object));
        assert_eq!(read, Err(ObjectError::Layout));
    }
    Ok(())
}

#[test]
fn a_word_the_element_type_excludes_is_refused() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    for (element_type, excluded) in [
        (ArrayElementType::Fixnum, Word::NIL),
        (ArrayElementType::Signed, Word::NIL),
        (ArrayElementType::Unsigned, Word::fixnum(-1)),
    ] {
        let ones = [Word::fixnum(1); 3];
        let numbers = make_specialized_array(&mut ctx, &runtime, element_type, &ones)?;
        assert_eq!(
            sequence_values(&ctx, array(numbers)),
            Ok(ones.to_vec()),
            "{element_type:?}"
        );
        let last = specialized_array_offset::DATA + 2;
        put(&mut ctx, numbers, last, excluded)?;
        assert_eq!(
            sequence_values(&ctx, array(numbers)),
            Err(ObjectError::TypeError),
            "{element_type:?}"
        );
    }
    Ok(())
}

#[test]
fn specialized_character_values_are_checked_when_read() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let characters = [
        Word::character(u32::from('a')),
        Word::character(u32::from('Z')),
    ];
    for element_type in [ArrayElementType::Character, ArrayElementType::BaseChar] {
        let vector = make_specialized_array(&mut ctx, &runtime, element_type, &characters)?;
        let sequence = Sequence::Array {
            object: vector,
            element_type,
        };
        assert_eq!(sequence_values(&ctx, sequence)?, characters);
        put(
            &mut ctx,
            vector,
            specialized_array_offset::DATA + 1,
            Word::NIL,
        )?;
        assert_eq!(sequence_values(&ctx, sequence), Err(ObjectError::TypeError));
    }
    Ok(())
}

#[test]
fn a_bit_vector_with_short_storage_returns_layout_error() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let vector = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        &[Word::fixnum(1)],
    )?;
    put(
        &mut ctx,
        vector,
        specialized_array_offset::LENGTH,
        Word::fixnum(1024),
    )?;
    let sequence = Sequence::Array {
        object: vector,
        element_type: ArrayElementType::Bit,
    };
    assert_eq!(sequence_values(&ctx, sequence), Err(ObjectError::Layout));
    Ok(())
}

#[test]
fn packed_bits_cross_word_boundaries_and_reject_damaged_storage() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let bits: Vec<_> = (0..65)
        .map(|index| Word::fixnum(i64::from(index % 3 == 0)))
        .collect();
    let vector = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &bits)?;
    assert_eq!(specialized_values(&ctx, vector, 0..65)?, bits);
    assert_eq!(specialized_values(&ctx, vector, 30..35)?, bits[30..35]);
    for range in [0..1, 31..32, 32..33, 64..65] {
        assert_eq!(
            specialized_values(&ctx, vector, range.clone())?,
            bits[range]
        );
    }
    assert_eq!(specialized_values(&ctx, vector, 1..1)?, []);
    assert_eq!(specialized_values(&ctx, vector, 65..65)?, []);
    assert_eq!(
        specialized_values(&ctx, vector, 65..66),
        Err(ObjectError::Layout)
    );
    let reversed = core::ops::Range { start: 2, end: 1 };
    assert_eq!(
        specialized_values(&ctx, vector, reversed),
        Err(ObjectError::Layout)
    );
    let header = header_over(&mut ctx, &runtime, vector)?;
    put(&mut ctx, header, STORAGE_INDEX, Word::fixnum(30))?;
    assert_eq!(header_values(&ctx, header)?, Some(bits[30..34].to_vec()));
    put(
        &mut ctx,
        vector,
        specialized_array_offset::DATA + 1,
        Word::NIL,
    )?;
    assert_eq!(
        specialized_values(&ctx, vector, 30..35),
        Err(ObjectError::Layout)
    );
    Ok(())
}

#[test]
fn nil_element_vector_reads_the_same_placeholders_as_aref() -> TestResult {
    let (runtime, mut ctx) = setup()?;
    let initial = ArrayElementType::Nil.default_initial_element();
    let vector = make_filled_vector(&mut ctx, &runtime, ArrayElementType::Nil, 3, initial)?;
    let sequence = Sequence::Array {
        object: vector,
        element_type: ArrayElementType::Nil,
    };
    assert_eq!(sequence_values(&ctx, sequence)?, vec![initial; 3]);
    assert_eq!(specialized_values(&ctx, vector, 1..3)?, vec![initial; 2]);
    assert_eq!(specialized_values(&ctx, vector, 3..3)?, []);
    assert_eq!(
        specialized_values(&ctx, vector, 2..4),
        Err(ObjectError::Layout)
    );
    Ok(())
}
