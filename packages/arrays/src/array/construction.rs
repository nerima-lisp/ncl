use super::{
    ArrayElementType, ArrayOptions, ObjectError, Runtime, ThreadContext, Word, allocate, layout,
    metadata_offset, validate_element, with_roots, write,
};
use ncl_object::with_root;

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
    if displaced_to.is_none() && displaced_index_offset != 0 {
        return Err(ObjectError::TypeError);
    }
    if displaced_to.is_some() && total.checked_add(displaced_index_offset).is_none() {
        return Err(ObjectError::Layout);
    }
    validate_initial_element(ctx, element_type, initial_element)?;
    if let Some(target) = displaced_to
        && let Ok(target_type) = super::array_element_type(ctx, target)
        && element_type != ArrayElementType::T
        && element_type != target_type
    {
        return Err(ObjectError::TypeError);
    }
    let rank = dimensions.len();
    let displaced = displaced_to.is_some();
    let storage = match displaced_to {
        Some(target) => target,
        None => make_filled_vector(ctx, runtime, ArrayElementType::T, total, initial_element)?,
    };
    with_roots(ctx, &[storage], |ctx, rooted| {
        let object = allocate(
            ctx,
            runtime,
            layout::widetag::NON_SIMPLE_ARRAY,
            metadata_offset(rank, 4),
        )?;
        let write_meta = |ctx: &mut ThreadContext, slot: usize, value: Word| {
            write(ctx, object, slot, value, layout::widetag::NON_SIMPLE_ARRAY)
        };
        write_meta(ctx, 0, element_type.as_word())?;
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
        let storage = rooted.first().ok_or(ObjectError::Layout)?;
        write_meta(ctx, metadata_offset(rank, 1), **storage)?;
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
        Ok(object)
    })
}

/// Reject an initial element that `element_type` cannot hold. An array of `nil`
/// takes its default, which stands for elements that were never stored.
fn validate_initial_element(
    ctx: &ThreadContext,
    element_type: ArrayElementType,
    element: Word,
) -> Result<(), ObjectError> {
    if element_type == ArrayElementType::Nil && element == element_type.default_initial_element() {
        return Ok(());
    }
    validate_element(ctx, element_type, element).map(|_| ())
}

/// Allocate a simple general, character, bit, or nil vector whose elements are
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
    let tag = match element_type {
        ArrayElementType::T => layout::widetag::SIMPLE_VECTOR,
        ArrayElementType::Character | ArrayElementType::BaseChar => layout::widetag::STRING,
        ArrayElementType::Bit | ArrayElementType::Nil => layout::widetag::SPECIALIZED_ARRAY,
        ArrayElementType::Fixnum
        | ArrayElementType::Signed
        | ArrayElementType::Unsigned
        | ArrayElementType::SingleFloat
        | ArrayElementType::DoubleFloat => return Err(ObjectError::Layout),
    };
    validate_initial_element(ctx, element_type, element)?;
    let length_word = Word::fixnum(i64::try_from(length).map_err(|_| ObjectError::Layout)?);
    let packed = element_type == ArrayElementType::Bit;
    let header = [element_type.as_word(), length_word];
    let typed = tag == layout::widetag::SPECIALIZED_ARRAY;
    let header = header.get(usize::from(!typed)..).unwrap_or_default();
    let data_words = element_type.data_words(length);
    let words = data_words
        .checked_add(header.len())
        .ok_or(ObjectError::Layout)?;
    let mut element = element;
    with_root(ctx, &mut element, |ctx, element| {
        let object = allocate(ctx, runtime, tag, words)?;
        ctx.write_object_words(object, tag, 0, header.iter().copied())?;
        let filled = |count: usize| {
            if packed && *element == Word::fixnum(1) {
                Word::fixnum((1 << count) - 1)
            } else {
                *element
            }
        };
        let full = filled(ArrayElementType::BITS_PER_WORD);
        let last = filled(match length % ArrayElementType::BITS_PER_WORD {
            0 => ArrayElementType::BITS_PER_WORD,
            rest => rest,
        });
        ctx.write_object_words(
            object,
            tag,
            header.len(),
            (0..data_words).map(|word| if word + 1 == data_words { last } else { full }),
        )?;
        Ok(object)
    })
}

#[cfg(test)]
mod tests {
    use super::make_array;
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
            make_array(&mut ctx, &runtime, &[1 << 23], base_options),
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
}
