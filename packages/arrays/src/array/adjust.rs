//! `ADJUST-ARRAY`.

use super::{
    ArrayElementType, ArrayOptions, MetadataField, ObjectError, Rank, Runtime, ThreadContext, Word,
    adjustable_array_p, array_dimensions, array_displacement, array_element_type,
    array_has_fill_pointer_p, array_row_major_ref, array_row_major_set, fill_pointer, layout,
    make_array, make_filled_vector, metadata_offset, widetag, write,
};
use ncl_object::{with_rooted_slice, with_roots};

/// Options for [`adjust_array`]. An omitted option keeps what the array has.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdjustOptions<'a> {
    /// Value of the elements the old array does not supply.
    pub initial_element: Option<Word>,
    /// Row-major contents that replace the old elements.
    pub contents: Option<&'a [Word]>,
    /// New fill pointer; only valid for an array that already has one.
    pub fill_pointer: Option<usize>,
    /// Array whose storage the result shares.
    pub displaced_to: Option<Word>,
    /// Element offset into the displaced-to array.
    pub displaced_index_offset: usize,
}

fn total_size(dimensions: &[usize]) -> Result<usize, ObjectError> {
    dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)
}

/// The row-major index in `old` of the element whose subscripts are those of
/// row-major `index` in `new`, or `None` when `old` has no such element.
fn same_subscripts(old: &[usize], new: &[usize], mut index: usize) -> Option<usize> {
    let mut result = 0;
    let mut stride = 1;
    for (&old, &new) in old.iter().zip(new).rev() {
        let subscript = index % new;
        index /= new;
        if subscript >= old {
            return None;
        }
        result += subscript * stride;
        stride *= old;
    }
    Some(result)
}

/// Whether reading `target` would read `object`. Displacement chains are
/// acyclic because [`adjust_array`] rejects the arrays for which this holds.
fn reaches(ctx: &ThreadContext, mut target: Word, object: Word) -> Result<bool, ObjectError> {
    while target != Word::NIL {
        if target == object {
            return Ok(true);
        }
        target = array_displacement(ctx, target)?.0;
    }
    Ok(false)
}

/// What the adjusted array keeps from the old one.
struct Shape {
    fill: Option<usize>,
    adjustable: bool,
}

/// Reject options that do not fit `object` and the new `dimensions`.
fn check_options(
    ctx: &ThreadContext,
    object: Word,
    dimensions: &[usize],
    options: &AdjustOptions<'_>,
) -> Result<Shape, ObjectError> {
    let total = total_size(dimensions)?;
    let non_simple = widetag(ctx, object) == Some(layout::widetag::NON_SIMPLE_ARRAY);
    let has_fill_pointer = non_simple && array_has_fill_pointer_p(ctx, object)?;
    if array_dimensions(ctx, object)?.len() != dimensions.len()
        || options.fill_pointer.is_some() && !has_fill_pointer
        || options.displaced_to.is_some()
            && (options.initial_element.is_some() || options.contents.is_some())
        || options.displaced_to.is_none() && options.displaced_index_offset != 0
        || options.initial_element.is_some()
            && (options.contents.is_some()
                || array_element_type(ctx, object)? == ArrayElementType::Nil)
        || options
            .contents
            .is_some_and(|contents| contents.len() != total)
    {
        return Err(ObjectError::TypeError);
    }
    let fill = if has_fill_pointer {
        let fill = match options.fill_pointer {
            Some(value) => value,
            None => fill_pointer(ctx, object)?,
        };
        if dimensions.first().is_none_or(|&length| fill > length) {
            return Err(ObjectError::TypeError);
        }
        Some(fill)
    } else {
        None
    };
    let adjustable = non_simple && adjustable_array_p(ctx, object)?;
    if let Some(target) = options.displaced_to {
        let end = total
            .checked_add(options.displaced_index_offset)
            .ok_or(ObjectError::Layout)?;
        if array_element_type(ctx, target)? != array_element_type(ctx, object)?
            || end > total_size(&array_dimensions(ctx, target)?)?
            || adjustable && reaches(ctx, target, object)?
        {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(Shape { fill, adjustable })
}

/// Return `object` with new dimensions, keeping each element at its subscripts.
///
/// An actually adjustable array is changed in place and returned. Any other
/// array is left alone and a new one is returned.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array, a change of rank, inconsistent
/// options, or a failed allocation.
pub fn adjust_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    dimensions: &[usize],
    options: AdjustOptions<'_>,
) -> Result<Word, ObjectError> {
    let element_type = array_element_type(ctx, object)?;
    let old_dimensions = array_dimensions(ctx, object)?;
    let total = total_size(dimensions)?;
    let Shape { fill, adjustable } = check_options(ctx, object, dimensions, &options)?;
    let default_element = element_type.default_initial_element();
    let initial = options.initial_element.unwrap_or(default_element);
    let roots = [object, initial, options.displaced_to.unwrap_or(Word::NIL)];
    with_roots(ctx, &roots, |ctx, rooted| {
        let [object, initial, target] = rooted else {
            return Err(ObjectError::Layout);
        };
        with_rooted_slice(
            ctx,
            options.contents.unwrap_or_default(),
            |ctx, contents| {
                let simple = !adjustable
                    && fill.is_none()
                    && options.displaced_to.is_none()
                    && dimensions.len() == 1
                    && matches!(
                        element_type,
                        ArrayElementType::T
                            | ArrayElementType::Character
                            | ArrayElementType::BaseChar
                            | ArrayElementType::Bit
                            | ArrayElementType::Nil
                    );
                let mut result = if simple {
                    make_filled_vector(ctx, runtime, element_type, total, **initial)?
                } else {
                    make_array(
                        ctx,
                        runtime,
                        dimensions,
                        ArrayOptions {
                            element_type,
                            initial_element: **initial,
                            adjustable,
                            fill_pointer: fill,
                            displaced_to: options.displaced_to.map(|_| **target),
                            displaced_index_offset: options.displaced_index_offset,
                        },
                    )?
                };
                ncl_object::with_root(ctx, &mut result, |ctx, result| {
                    if options.contents.is_some() {
                        for (index, value) in contents.iter().enumerate() {
                            array_row_major_set(ctx, *result, index, *value)?;
                        }
                    } else if options.displaced_to.is_none()
                        && element_type != ArrayElementType::Nil
                    {
                        copy_elements(ctx, **object, &old_dimensions, *result, dimensions)?;
                    }
                    if !adjustable {
                        return Ok(*result);
                    }
                    replace(ctx, **object, *result, dimensions.len())?;
                    Ok(**object)
                })
            },
        )
    })
}

/// The object holding the elements of an array one to a payload word, its
/// widetag, and the slot of its first element. `None` for an array that shares
/// or packs its elements.
fn own_words(ctx: &ThreadContext, array: Word) -> Result<Option<(Word, u8, usize)>, ObjectError> {
    match widetag(ctx, array) {
        Some(tag @ layout::widetag::SIMPLE_VECTOR) => {
            Ok(Some((array, tag, layout::simple_vector_offset::DATA)))
        }
        Some(tag @ layout::widetag::STRING) => Ok(Some((array, tag, layout::string_offset::DATA))),
        Some(tag @ layout::widetag::NON_SIMPLE_ARRAY) => {
            if array_displacement(ctx, array)?.0 != Word::NIL {
                return Ok(None);
            }
            let rank = super::length(ctx, array, tag, layout::array_offset::RANK)?;
            let storage = super::read(
                ctx,
                array,
                metadata_offset(Rank(rank), MetadataField::Storage),
                tag,
            )?;
            own_words(ctx, storage)
        }
        Some(_) | None => Ok(None),
    }
}

/// Copy the elements of `old` to the same subscripts of `new`, an array with
/// the same rank and element type.
fn copy_elements(
    ctx: &mut ThreadContext,
    old: Word,
    old_dimensions: &[usize],
    new: Word,
    new_dimensions: &[usize],
) -> Result<(), ObjectError> {
    if let (&[old_length], &[new_length]) = (old_dimensions, new_dimensions)
        && let Some((source, source_tag, from)) = own_words(ctx, old)?
        && let Some((target, target_tag, to)) = own_words(ctx, new)?
    {
        let end = from
            .checked_add(old_length.min(new_length))
            .ok_or(ObjectError::Layout)?;
        let elements = ctx.read_object_words(source, source_tag, from..end)?;
        return ctx.write_object_words(target, target_tag, to, elements.into_iter());
    }
    for index in 0..total_size(new_dimensions)? {
        if let Some(same) = same_subscripts(old_dimensions, new_dimensions, index) {
            let value = array_row_major_ref(ctx, old, same)?;
            array_row_major_set(ctx, new, index, value)?;
        }
    }
    Ok(())
}

/// Give `object` the shape and storage of `source`, an array of the same rank.
fn replace(
    ctx: &mut ThreadContext,
    object: Word,
    source: Word,
    rank: usize,
) -> Result<(), ObjectError> {
    for slot in layout::array_offset::DYNAMIC_BASE..crate::metadata_end(Rank(rank)) {
        let value = super::read(ctx, source, slot, layout::widetag::NON_SIMPLE_ARRAY)?;
        write(ctx, object, slot, value, layout::widetag::NON_SIMPLE_ARRAY)?;
    }
    Ok(())
}
