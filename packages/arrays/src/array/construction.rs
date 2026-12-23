use super::{
    ArrayElementType, ArrayOptions, ObjectError, Runtime, ThreadContext, Word, allocate, layout,
    metadata_offset, validate_element, with_roots, write,
};
use ncl_object::{put, with_root};

const fn element_type_code(element_type: ArrayElementType) -> i64 {
    match element_type {
        ArrayElementType::T => 0,
        ArrayElementType::Bit => 1,
        ArrayElementType::Character => 2,
        ArrayElementType::BaseChar => 3,
        ArrayElementType::Fixnum => 4,
        ArrayElementType::Signed => 5,
        ArrayElementType::Unsigned => 6,
        ArrayElementType::SingleFloat => 7,
        ArrayElementType::DoubleFloat => 8,
    }
}

/// Allocate a general, possibly displaced, multidimensional array.
///
/// # Errors
///
/// Returns [`ObjectError`] when dimensions, options, or allocation are invalid.
pub fn make_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dimensions: &[usize],
    options: ArrayOptions,
) -> Result<Word, ObjectError> {
    let ArrayOptions {
        element_type,
        initial_element,
        adjustable,
        fill_pointer,
        displaced_to,
        displaced_index_offset,
    } = options;
    if fill_pointer.is_some() && dimensions.len() != 1 {
        return Err(ObjectError::TypeError);
    }
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    if fill_pointer.is_some_and(|value| value > dimensions[0]) {
        return Err(ObjectError::TypeError);
    }
    if displaced_to.is_some() && total.checked_add(displaced_index_offset).is_none() {
        return Err(ObjectError::Layout);
    }
    validate_element(ctx, element_type, initial_element)?;
    if let Some(target) = displaced_to
        && let Ok(target_type) = super::array_element_type(ctx, target)
        && element_type != ArrayElementType::T
        && element_type != target_type
    {
        return Err(ObjectError::TypeError);
    }
    let rank = dimensions.len();
    let capacity = if adjustable && fill_pointer.is_some() && displaced_to.is_none() {
        total.checked_mul(2).ok_or(ObjectError::Layout)?
    } else {
        total
    };
    let data_offset = metadata_offset(rank, 5);
    let displaced = displaced_to.is_some();
    let displaced_to = displaced_to.unwrap_or(Word::NIL);
    with_roots(ctx, &[initial_element, displaced_to], |ctx, rooted| {
        let object = allocate(
            ctx,
            runtime,
            layout::widetag::NON_SIMPLE_ARRAY,
            data_offset
                .checked_add(capacity)
                .ok_or(ObjectError::Layout)?,
        )?;
        let write_meta = |ctx: &mut ThreadContext, slot: usize, value: Word| {
            write(ctx, object, slot, value, layout::widetag::NON_SIMPLE_ARRAY)
        };
        write_meta(ctx, 0, Word::fixnum(element_type_code(element_type)))?;
        write_meta(
            ctx,
            1,
            Word::fixnum(i64::try_from(dimensions.len()).map_err(|_| ObjectError::Layout)?),
        )?;
        for (index, dimension) in dimensions.iter().copied().enumerate() {
            write_meta(
                ctx,
                2 + index,
                Word::fixnum(i64::try_from(dimension).map_err(|_| ObjectError::Layout)?),
            )?;
        }
        let fp = match fill_pointer {
            Some(value) => i64::try_from(value).map_err(|_| ObjectError::Layout)?,
            None => -1,
        };
        write_meta(ctx, metadata_offset(rank, 0), Word::fixnum(fp))?;
        write_meta(ctx, metadata_offset(rank, 1), *rooted[1])?;
        write_meta(
            ctx,
            metadata_offset(rank, 2),
            Word::fixnum(i64::try_from(displaced_index_offset).map_err(|_| ObjectError::Layout)?),
        )?;
        let mut flags = 0;
        if adjustable {
            flags |= layout::array_offset::FLAG_ADJUSTABLE;
        }
        if fill_pointer.is_some() {
            flags |= layout::array_offset::FLAG_HAS_FILL_POINTER;
        }
        if displaced {
            flags |= layout::array_offset::FLAG_DISPLACED;
        }
        write_meta(
            ctx,
            metadata_offset(rank, 3),
            Word::fixnum(i64::try_from(flags).map_err(|_| ObjectError::Layout)?),
        )?;
        write_meta(
            ctx,
            metadata_offset(rank, 4),
            Word::fixnum(i64::try_from(capacity).map_err(|_| ObjectError::Layout)?),
        )?;
        for index in 0..capacity {
            write_meta(ctx, data_offset + index, *rooted[0])?;
        }
        Ok(object)
    })
}

/// Allocate a simple general vector, string, or bit vector whose elements are
/// all `element`. The heap limit rejects an oversized `length` before any work
/// proportional to it is done.
///
/// # Errors
///
/// Returns [`ObjectError::Layout`] for an element type without a simple
/// representation, and otherwise the element validation or allocation error.
pub fn make_filled_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    length: usize,
    element: Word,
) -> Result<Word, ObjectError> {
    let (tag, length_slot, data_offset) = match element_type {
        ArrayElementType::T => (layout::widetag::SIMPLE_VECTOR, 0, 1),
        ArrayElementType::Character | ArrayElementType::BaseChar => (
            layout::widetag::STRING,
            layout::string_offset::LENGTH,
            layout::string_offset::DATA,
        ),
        ArrayElementType::Bit => (
            layout::widetag::SPECIALIZED_ARRAY,
            layout::specialized_array_offset::LENGTH,
            layout::specialized_array_offset::DATA,
        ),
        ArrayElementType::Fixnum
        | ArrayElementType::Signed
        | ArrayElementType::Unsigned
        | ArrayElementType::SingleFloat
        | ArrayElementType::DoubleFloat => return Err(ObjectError::Layout),
    };
    validate_element(ctx, element_type, element)?;
    let words = length.checked_add(data_offset).ok_or(ObjectError::Layout)?;
    let mut element = element;
    with_root(ctx, &mut element, |ctx, element| {
        let object = allocate(ctx, runtime, tag, words)?;
        if element_type == ArrayElementType::Bit {
            put(
                ctx,
                object,
                layout::specialized_array_offset::ELEMENT_TYPE,
                Word::fixnum(element_type_code(element_type)),
            )?;
        }
        put(
            ctx,
            object,
            length_slot,
            Word::fixnum(i64::try_from(length).map_err(|_| ObjectError::Layout)?),
        )?;
        for index in data_offset..words {
            put(ctx, object, index, *element)?;
        }
        Ok(object)
    })
}

#[cfg(test)]
mod tests {
    use super::{make_array, make_filled_vector};
    use crate::{ArrayElementType, ArrayOptions, ObjectError, Runtime, ThreadContext, Word};

    #[test]
    fn capacity_overflow_is_reported_as_layout_error() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        crate::register_layouts(&runtime).unwrap_or_else(|error| panic!("layouts: {error:?}"));
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));

        let result = make_array(
            &mut ctx,
            &runtime,
            &[usize::MAX / 2 + 1],
            ArrayOptions {
                element_type: ArrayElementType::T,
                initial_element: Word::NIL,
                adjustable: true,
                fill_pointer: Some(0),
                displaced_to: None,
                displaced_index_offset: 0,
            },
        );
        assert_eq!(result, Err(ObjectError::Layout));

        let base_options = ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        };
        for (dimensions, fill_pointer) in [(&[1][..], 2), (&[1, 1][..], 0)] {
            assert_eq!(
                make_array(
                    &mut ctx,
                    &runtime,
                    dimensions,
                    ArrayOptions {
                        fill_pointer: Some(fill_pointer),
                        ..base_options
                    },
                ),
                Err(ObjectError::TypeError)
            );
        }
        let target = ncl_object::make_simple_vector(&mut ctx, &runtime, &[Word::fixnum(0)])
            .unwrap_or_else(|error| panic!("target: {error:?}"));
        assert_eq!(
            make_array(
                &mut ctx,
                &runtime,
                &[1],
                ArrayOptions {
                    element_type: ArrayElementType::Bit,
                    initial_element: Word::fixnum(0),
                    displaced_to: Some(target),
                    ..base_options
                },
            ),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            make_array(
                &mut ctx,
                &runtime,
                &[1],
                ArrayOptions {
                    displaced_to: Some(Word::TRUE),
                    displaced_index_offset: usize::MAX,
                    ..base_options
                },
            ),
            Err(ObjectError::Layout)
        );
        assert_eq!(
            make_array(&mut ctx, &runtime, &[usize::MAX], base_options),
            Err(ObjectError::Layout)
        );
        assert!(matches!(
            make_array(&mut ctx, &runtime, &[1 << 20], base_options),
            Err(ObjectError::Storage(_))
        ));
        if let Some(large_dimension) = usize::try_from(i64::MAX)
            .ok()
            .and_then(|value| value.checked_add(1))
        {
            assert_eq!(
                make_array(&mut ctx, &runtime, &[0, large_dimension], base_options,),
                Err(ObjectError::Layout)
            );
            assert_eq!(
                make_array(
                    &mut ctx,
                    &runtime,
                    &[0, 0],
                    ArrayOptions {
                        displaced_to: Some(Word::TRUE),
                        displaced_index_offset: large_dimension,
                        ..base_options
                    },
                ),
                Err(ObjectError::Layout)
            );
        }
    }

    #[test]
    fn filled_vectors_use_the_simple_representations() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        crate::register_layouts(&runtime)?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;

        let vector = make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 2, Word::TRUE)?;
        assert_eq!(ncl_object::simple_vector_length(&ctx, vector)?, 2);
        assert_eq!(ncl_object::simple_vector_ref(&ctx, vector, 1)?, Word::TRUE);
        let string = make_filled_vector(
            &mut ctx,
            &runtime,
            ArrayElementType::Character,
            2,
            Word::character(u32::from('a')),
        )?;
        assert_eq!(ncl_object::string_length(&ctx, string)?, 2);
        assert_eq!(ncl_object::string_ref(&ctx, string, 1)?, 'a');
        let bits = make_filled_vector(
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

        assert_eq!(
            make_filled_vector(
                &mut ctx,
                &runtime,
                ArrayElementType::Fixnum,
                1,
                Word::fixnum(0)
            ),
            Err(ObjectError::Layout)
        );
        assert_eq!(
            make_filled_vector(&mut ctx, &runtime, ArrayElementType::Bit, 1, Word::NIL),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            make_filled_vector(
                &mut ctx,
                &runtime,
                ArrayElementType::T,
                usize::MAX,
                Word::NIL
            ),
            Err(ObjectError::Layout)
        );
        assert!(matches!(
            make_filled_vector(&mut ctx, &runtime, ArrayElementType::T, 1 << 60, Word::NIL),
            Err(ObjectError::Storage(_))
        ));
        Ok(())
    }
}
