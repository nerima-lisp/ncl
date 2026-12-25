use super::{ArrayElementType, length, read, write};
use crate::{Runtime, ThreadContext};
use ncl_object::{Word, make_simple_vector, make_string};

#[test]
fn element_type_decoding_and_low_level_array_access_are_explicit() {
    for (value, expected) in [
        (0, ArrayElementType::T),
        (1, ArrayElementType::Bit),
        (2, ArrayElementType::Character),
        (3, ArrayElementType::BaseChar),
        (4, ArrayElementType::Fixnum),
        (5, ArrayElementType::Signed),
        (6, ArrayElementType::Unsigned),
        (7, ArrayElementType::SingleFloat),
        (8, ArrayElementType::DoubleFloat),
        (9, ArrayElementType::Nil),
    ] {
        assert_eq!(
            ArrayElementType::from_word(Word::fixnum(value)),
            Ok(expected)
        );
    }
    assert_eq!(
        ArrayElementType::from_word(Word::fixnum(10)),
        Err(crate::ObjectError::Layout)
    );
    assert_eq!(
        ArrayElementType::from_word(Word::TRUE),
        Err(crate::ObjectError::Layout)
    );

    let runtime_result = Runtime::new();
    assert!(runtime_result.is_ok());
    let Ok(runtime) = runtime_result else { return };
    let mut context = ThreadContext::new();
    let register_result = context.register(&runtime);
    assert!(register_result.is_ok());
    if register_result.is_err() {
        return;
    }
    let vector =
        make_simple_vector(&mut context, &runtime, &[Word::fixnum(3)]).unwrap_or(Word::NIL);
    assert_eq!(
        length(
            &context,
            vector,
            ncl_object::layout::widetag::SIMPLE_VECTOR,
            0
        ),
        Ok(1)
    );
    assert_eq!(
        read(
            &context,
            vector,
            1,
            ncl_object::layout::widetag::SIMPLE_VECTOR
        ),
        Ok(Word::fixnum(3))
    );
    assert!(
        write(
            &mut context,
            vector,
            1,
            Word::fixnum(4),
            ncl_object::layout::widetag::SIMPLE_VECTOR
        )
        .is_ok()
    );
    assert_eq!(
        read(&context, vector, 1, ncl_object::layout::widetag::STRING),
        Err(crate::ObjectError::TypeError)
    );
    assert_eq!(
        length(
            &context,
            Word::NIL,
            ncl_object::layout::widetag::SIMPLE_VECTOR,
            0
        ),
        Err(crate::ObjectError::TypeError)
    );
    let string = make_string(&mut context, &runtime, &['x']).unwrap_or(Word::NIL);
    assert_eq!(
        read(&context, string, 1, ncl_object::layout::widetag::STRING),
        Ok(Word::character('x' as u32))
    );
    assert_eq!(
        write(
            &mut context,
            string,
            2,
            Word::NIL,
            ncl_object::layout::widetag::STRING,
        ),
        Err(crate::ObjectError::Storage(
            ncl_object::StorageCondition::ThreadNotRegistered
        ))
    );
}

#[test]
fn filled_vectors_use_the_simple_representations() -> Result<(), crate::ObjectError> {
    let runtime = Runtime::new()?;
    crate::register_layouts(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let vector = crate::make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 2, Word::TRUE)?;
    assert_eq!(ncl_object::simple_vector_length(&ctx, vector)?, 2);
    assert_eq!(ncl_object::simple_vector_ref(&ctx, vector, 1)?, Word::TRUE);
    let string = crate::make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Character,
        2,
        Word::character(u32::from('a')),
    )?;
    assert_eq!(ncl_object::string_length(&ctx, string)?, 2);
    assert_eq!(ncl_object::string_ref(&ctx, string, 1)?, 'a');
    let bits = crate::make_filled_vector(
        &mut ctx,
        &runtime,
        ArrayElementType::Bit,
        2,
        Word::fixnum(1),
    )?;
    assert_eq!(
        ncl_object::specialized_array_element_type(&ctx, bits)?,
        ArrayElementType::Bit
    );
    assert_eq!(
        ncl_object::specialized_array_ref(&ctx, bits, 1)?,
        Word::fixnum(1)
    );

    for (element_type, length, element, error) in [
        (
            ArrayElementType::Fixnum,
            1,
            Word::fixnum(0),
            crate::ObjectError::Layout,
        ),
        (
            ArrayElementType::Bit,
            1,
            Word::NIL,
            crate::ObjectError::TypeError,
        ),
        (
            ArrayElementType::T,
            usize::MAX,
            Word::NIL,
            crate::ObjectError::Layout,
        ),
        (
            ArrayElementType::T,
            usize::MAX / 2 + 1,
            Word::NIL,
            crate::ObjectError::Layout,
        ),
    ] {
        assert_eq!(
            crate::make_filled_vector(&mut ctx, &runtime, element_type, length, element),
            Err(error)
        );
    }
    assert!(matches!(
        crate::make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 1 << 60, Word::NIL),
        Err(crate::ObjectError::Storage(_))
    ));
    Ok(())
}

#[test]
fn filled_vector_elements_survive_a_collection() -> Result<(), crate::ObjectError> {
    let runtime = Runtime::new()?;
    crate::register_layouts(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let mut element = make_string(&mut ctx, &runtime, &['g', 'c'])?;
    let mut vector = ncl_object::with_root(&mut ctx, &mut element, |ctx, element| {
        crate::make_filled_vector(ctx, &runtime, ArrayElementType::T, 3, *element)
    })?;
    ncl_object::with_root(&mut ctx, &mut vector, |ctx, vector| {
        ctx.collect(true)?;
        let stored = ncl_object::simple_vector_ref(ctx, *vector, 2)?;
        assert_eq!(ncl_object::string_length(ctx, stored)?, 2);
        assert_eq!(ncl_object::string_ref(ctx, stored, 0)?, 'g');
        Ok(())
    })
}
