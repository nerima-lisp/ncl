use super::{
    AdjustOptions, ArrayElementType, MetadataField, ObjectError, Rank, Runtime, ThreadContext, Word,
    adjust_array, adjustable_array_p, array_dimensions, array_element_type, array_row_major_ref,
    array_row_major_set, fill_pointer, layout, metadata_offset, set_fill_pointer, validate_element,
    with_roots,
};

/// The parts of a vector with a fill pointer that a push needs.
struct FillVector {
    element_type: Word,
    size: usize,
    fill: usize,
    storage: Word,
    offset: usize,
}

impl FillVector {
    fn read(ctx: &mut ThreadContext, object: Word) -> Result<Self, ObjectError> {
        ctx.thread_access()
            .with_object_words(object, |widetag, payload| {
                if widetag != layout::widetag::NON_SIMPLE_ARRAY {
                    return Err(ObjectError::TypeError);
                }
                let word = |slot| payload(slot).ok_or(ObjectError::Layout);
                let index = |slot| {
                    word(slot)?
                        .as_fixnum()
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or(ObjectError::Layout)
                };
                let rank = index(layout::array_offset::RANK)?;
                let flags = word(metadata_offset(Rank(rank), MetadataField::Flags))?
                    .as_fixnum()
                    .and_then(|flags| u64::try_from(flags).ok())
                    .ok_or(ObjectError::Layout)?;
                if flags & layout::array_offset::FLAG_HAS_FILL_POINTER == 0 {
                    return Err(ObjectError::TypeError);
                }
                Ok(Self {
                    element_type: word(layout::array_offset::ELEMENT_TYPE)?,
                    size: if rank == 1 {
                        index(layout::array_offset::DYNAMIC_BASE)?
                    } else {
                        0
                    },
                    fill: index(metadata_offset(Rank(rank), MetadataField::FillPointer))?,
                    storage: word(metadata_offset(Rank(rank), MetadataField::Storage))?,
                    offset: index(metadata_offset(Rank(rank), MetadataField::Offset))?,
                })
            })
            .ok_or(ObjectError::TypeError)?
    }
}

/// Push an element into a vector with a fill pointer, returning its old pointer.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid vector or malformed layout.
pub fn vector_push(
    ctx: &mut ThreadContext,
    object: Word,
    value: Word,
) -> Result<Option<usize>, ObjectError> {
    let vector = FillVector::read(ctx, object)?;
    if vector.fill >= vector.size {
        return Ok(None);
    }
    validate_element(
        ctx,
        ArrayElementType::from_word(vector.element_type)?,
        value,
    )?;
    let index = vector
        .offset
        .checked_add(vector.fill)
        .ok_or(ObjectError::Layout)?;
    let simple_vector = layout::widetag::SIMPLE_VECTOR;
    let slot = layout::simple_vector_offset::DATA
        .checked_add(index)
        .ok_or(ObjectError::Layout)?;
    let stored =
        ctx.write_object_words(vector.storage, simple_vector, slot, core::iter::once(value));
    if stored.is_err() {
        array_row_major_set(ctx, vector.storage, index, value)?;
    }
    let next = i64::try_from(vector.fill + 1).map_err(|_| ObjectError::Layout)?;
    ncl_object::put(
        ctx,
        object,
        metadata_offset(Rank(1), MetadataField::FillPointer),
        Word::fixnum(next),
    )?;
    Ok(Some(vector.fill))
}

/// Push an element, extending the vector when its current capacity is exhausted.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid vector, extension, or malformed layout.
pub fn vector_push_extend(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    value: Word,
    extension: usize,
) -> Result<(usize, Word), ObjectError> {
    if extension == 0 {
        return Err(ObjectError::TypeError);
    }
    if let Some(index) = vector_push(ctx, object, value)? {
        return Ok((index, object));
    }
    let dimensions = array_dimensions(ctx, object)?;
    let &[size] = dimensions.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    if !adjustable_array_p(ctx, object)? {
        return Err(ObjectError::TypeError);
    }
    validate_element(ctx, array_element_type(ctx, object)?, value)?;
    // `extension` is a minimum; doubling keeps repeated pushes linear overall.
    let new_length = size
        .checked_add(extension.max(size))
        .ok_or(ObjectError::Layout)?;
    with_roots(ctx, &[object, value], |ctx, rooted| {
        let [object, value] = rooted else {
            return Err(ObjectError::Layout);
        };
        adjust_array(
            ctx,
            runtime,
            **object,
            &[new_length],
            AdjustOptions::default(),
        )?;
        let index = vector_push(ctx, **object, **value)?.ok_or(ObjectError::Layout)?;
        Ok((index, **object))
    })
}

/// Pop the most recently pushed element from a vector.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid vector, empty fill pointer, or malformed layout.
pub fn vector_pop(ctx: &mut ThreadContext, object: Word) -> Result<Word, ObjectError> {
    let pointer = fill_pointer(ctx, object)?;
    if pointer == 0 {
        return Err(ObjectError::TypeError);
    }
    let index = pointer - 1;
    let value = array_row_major_ref(ctx, object, index)?;
    set_fill_pointer(ctx, object, index)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::vector_push_extend;
    use crate::{ArrayElementType, ArrayOptions, Runtime, ThreadContext, Word, make_array};

    #[test]
    fn vector_push_extend_roots_value_during_adjustment() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        crate::register_layouts(&runtime).unwrap_or_else(|error| panic!("layouts: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        ctx.set_gc_stress(true);
        ctx.set_strict_forwarding(true);

        let mut vector = make_array(
            &mut ctx,
            &runtime,
            &[1],
            ArrayOptions {
                element_type: ArrayElementType::T,
                initial_element: Word::NIL,
                adjustable: true,
                fill_pointer: Some(1),
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )
        .unwrap_or_else(|error| panic!("vector: {error:?}"));
        let token = ncl_object::push_root(&mut ctx, &mut vector);
        let value = ncl_object::make_string(&mut ctx, &runtime, &['v'])
            .unwrap_or_else(|error| panic!("value: {error:?}"));

        let (_, adjusted) = vector_push_extend(&mut ctx, &runtime, vector, value, 1)
            .unwrap_or_else(|error| panic!("push: {error:?}"));
        let stored = crate::array_row_major_ref(&ctx, adjusted, 1)
            .unwrap_or_else(|error| panic!("read: {error:?}"));
        assert_eq!(ncl_object::string_ref(&ctx, stored, 0), Ok('v'));

        let next_value = ncl_object::make_string(&mut ctx, &runtime, &['w'])
            .unwrap_or_else(|error| panic!("next value: {error:?}"));
        let (next_index, grown) = vector_push_extend(&mut ctx, &runtime, vector, next_value, 1)
            .unwrap_or_else(|error| panic!("grow: {error:?}"));
        assert_eq!(next_index, 2);
        vector = grown;
        assert_eq!(crate::array_dimensions(&ctx, vector), Ok(vec![4]));
        let stored = crate::array_row_major_ref(&ctx, vector, 2)
            .unwrap_or_else(|error| panic!("read grown value: {error:?}"));
        assert_eq!(ncl_object::string_ref(&ctx, stored, 0), Ok('w'));

        let spare = make_array(
            &mut ctx,
            &runtime,
            &[2],
            ArrayOptions {
                element_type: ArrayElementType::T,
                initial_element: Word::NIL,
                adjustable: true,
                fill_pointer: Some(0),
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )
        .unwrap_or_else(|error| panic!("spare vector: {error:?}"));
        let (spare_index, unchanged) =
            vector_push_extend(&mut ctx, &runtime, spare, Word::fixnum(12), 1)
                .unwrap_or_else(|error| panic!("push with spare capacity: {error:?}"));
        assert_eq!(spare_index, 0);
        assert_eq!(unchanged, spare);
        assert_eq!(
            crate::array_row_major_ref(&ctx, unchanged, 0),
            Ok(Word::fixnum(12))
        );
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}
