//! Simple vectors, strings, and bit vectors built from one repeated element.

use ncl_arrays::{ArrayElementType, make_filled_vector, specialized_array_element_type};
use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, simple_vector_length, simple_vector_ref,
    specialized_array_ref, string_length, string_ref,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    ncl_arrays::register_layouts(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

#[test]
fn filled_vectors_use_the_simple_representations() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let vector = make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 2, Word::TRUE)?;
    assert_eq!(simple_vector_length(&ctx, vector)?, 2);
    assert_eq!(simple_vector_ref(&ctx, vector, 1)?, Word::TRUE);
    let string = make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Character,
        2,
        Word::character(u32::from('a')),
    )?;
    assert_eq!(string_length(&ctx, string)?, 2);
    assert_eq!(string_ref(&ctx, string, 1)?, 'a');
    let bits = make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        2,
        Word::fixnum(1),
    )?;
    assert_eq!(
        specialized_array_element_type(&ctx, bits)?,
        ArrayElementType::Bit
    );
    assert_eq!(specialized_array_ref(&ctx, bits, 1)?, Word::fixnum(1));
    Ok(())
}

#[test]
fn filled_vectors_reject_unsupported_types_elements_and_lengths() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    for (element_type, length, element, expected) in [
        (
            ArrayElementType::Fixnum,
            1,
            Word::fixnum(0),
            ObjectError::Layout,
        ),
        (ArrayElementType::Bit, 1, Word::NIL, ObjectError::TypeError),
        (
            ArrayElementType::T,
            usize::MAX,
            Word::NIL,
            ObjectError::Layout,
        ),
    ] {
        assert_eq!(
            make_filled_vector(&mut ctx, &runtime, element_type, length, element),
            Err(expected)
        );
    }
    assert!(matches!(
        make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 1 << 60, Word::NIL),
        Err(ObjectError::Storage(_))
    ));
    Ok(())
}
