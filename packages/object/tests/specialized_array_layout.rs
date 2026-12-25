//! Reads and writes of specialized arrays whose representation is damaged.

use ncl_object::{
    ArrayElementType, ObjectError, Runtime, ThreadContext, Word, array_dimensions, array_offset,
    make_simple_vector, make_specialized_array, put, specialized_array_element_type,
    specialized_array_offset, specialized_array_ref, specialized_array_set, widetag,
};

#[test]
fn only_specialized_arrays_have_specialized_elements() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let general = make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    for object in [general, Word::fixnum(1)] {
        assert_eq!(
            specialized_array_ref(&ctx, object, 0),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            specialized_array_set(&mut ctx, object, 0, Word::fixnum(1)),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            specialized_array_element_type(&ctx, object),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn a_damaged_specialized_array_is_reported() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    // The last case reads an index that only the overwritten length allows.
    for (slot, value, index) in [
        (specialized_array_offset::LENGTH, Word::NIL, 0),
        (specialized_array_offset::LENGTH, Word::fixnum(-1), 0),
        (specialized_array_offset::ELEMENT_TYPE, Word::fixnum(99), 0),
        (specialized_array_offset::DATA, Word::NIL, 0),
        (specialized_array_offset::LENGTH, Word::fixnum(1000), 999),
    ] {
        let bits = make_specialized_array(
            &mut ctx,
            &runtime,
            ArrayElementType::Bit,
            &[Word::fixnum(1)],
        )?;
        put(&mut ctx, bits, slot, value)?;
        assert_eq!(
            specialized_array_ref(&ctx, bits, index),
            Err(ObjectError::Layout),
            "slot {slot}: {value:?}"
        );
        assert_eq!(
            specialized_array_set(&mut ctx, bits, index, Word::fixnum(0)),
            Err(ObjectError::Layout),
            "slot {slot}: {value:?}"
        );
    }
    let bits = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &[])?;
    put(&mut ctx, bits, specialized_array_offset::LENGTH, Word::NIL)?;
    assert_eq!(array_dimensions(&ctx, bits), Err(ObjectError::Layout));

    let general = ncl_object::allocate(&mut ctx, &runtime, widetag::NON_SIMPLE_ARRAY, 7)?;
    put(&mut ctx, general, array_offset::RANK, Word::NIL)?;
    assert_eq!(array_dimensions(&ctx, general), Err(ObjectError::Layout));
    Ok(())
}
