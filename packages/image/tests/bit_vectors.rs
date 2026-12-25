//! Save and load of simple bit vectors, whose payload packs several bits.

use ncl_image::{ImageError, load, save};
use ncl_object::{
    ArrayElementType, ObjectError, Runtime, ThreadContext, Word, array_dimensions,
    make_specialized_array, specialized_array_element_type, specialized_array_offset,
    specialized_array_ref, widetag,
};

fn bits(length: usize) -> Vec<Word> {
    (0..length)
        .map(|index| Word::fixnum(i64::from(index.is_multiple_of(3))))
        .collect()
}

fn payload(ctx: &ThreadContext, vector: Word, length: usize) -> Result<Vec<Word>, ObjectError> {
    let first = specialized_array_offset::DATA;
    let slots = first..first + ArrayElementType::Bit.data_words(length);
    ctx.read_object_words(vector, widetag::SPECIALIZED_ARRAY, slots)
}

#[test]
fn bit_vectors_round_trip_around_the_word_size() -> Result<(), ImageError> {
    for length in [0, 1, 31, 32, 33, 64, 65] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let elements = bits(length);
        let vector = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &elements)?;
        let image = save(&runtime, &mut ctx, &[vector], &[])?;

        let restored = Runtime::new()?;
        let mut other = ThreadContext::new();
        other.register(&restored)?;
        other.set_gc_stress(true);
        for vector in load(&image, &restored, &mut other)?.roots {
            assert_eq!(array_dimensions(&other, vector), Ok(vec![length]));
            assert_eq!(
                specialized_array_element_type(&other, vector),
                Ok(ArrayElementType::Bit)
            );
            let read: Result<Vec<Word>, ObjectError> = (0..length)
                .map(|index| specialized_array_ref(&other, vector, index))
                .collect();
            assert_eq!(read, Ok(elements.clone()));
            assert_eq!(
                payload(&other, vector, length),
                ArrayElementType::Bit.encode(&elements)
            );
        }
    }
    Ok(())
}
