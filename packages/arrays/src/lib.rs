//! Common Lisp array model and operations.

use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, allocate, layout, simple_vector_ref,
    simple_vector_set, specialized_array_ref, specialized_array_set, string_ref, string_set,
    with_roots,
};
/// Options for constructing a non-simple array.
#[derive(Clone, Copy, Debug)]
pub struct ArrayOptions {
    /// Element representation for this array.
    pub element_type: ArrayElementType,
    /// Value used to initialize all elements.
    pub initial_element: Word,
    /// Whether the array may be resized.
    pub adjustable: bool,
    /// Optional logical length for a vector with fill pointer.
    pub fill_pointer: Option<usize>,
    /// Optional array whose storage is shared with this array.
    pub displaced_to: Option<Word>,
    /// Element offset into the displaced-to array.
    pub displaced_index_offset: usize,
}
pub(crate) use ncl_object::validate_array_element as validate_element;
pub use ncl_object::{ArrayElementType, array_dimensions, specialized_array_element_type};

#[path = "array/adjust.rs"]
mod adjust;
pub use adjust::{AdjustOptions, adjust_array};

#[path = "array/queries.rs"]
mod queries;
pub use queries::{is_string, vector_length};

#[path = "array/construction.rs"]
mod construction;
pub use construction::{make_array, make_filled_vector};

#[path = "array/strings.rs"]
mod strings;
pub use strings::string_text;

#[path = "array/vector_ops.rs"]
mod vector_ops;
pub use vector_ops::{vector_pop, vector_push, vector_push_extend};

#[derive(Clone, Copy)]
struct Rank(usize);

#[derive(Clone, Copy)]
enum MetadataField {
    FillPointer,
    Storage,
    Offset,
    Flags,
}

const fn metadata_offset(rank: Rank, field: MetadataField) -> usize {
    let field = match field {
        MetadataField::FillPointer => 0,
        MetadataField::Storage => 1,
        MetadataField::Offset => 2,
        MetadataField::Flags => 3,
    };
    layout::array_offset::DYNAMIC_BASE + rank.0 + field
}

const fn metadata_end(rank: Rank) -> usize {
    layout::array_offset::DYNAMIC_BASE + rank.0 + 4
}

pub(crate) fn read(
    ctx: &ThreadContext,
    object: Word,
    slot: usize,
    tag: u8,
) -> Result<Word, ObjectError> {
    ncl_object::get(ctx, object, tag, slot)
}
pub(crate) fn write(
    ctx: &mut ThreadContext,
    object: Word,
    slot: usize,
    value: Word,
    tag: u8,
) -> Result<(), ObjectError> {
    read(ctx, object, slot, tag)?;
    ncl_object::put(ctx, object, slot, value)
}

pub(crate) fn length(
    ctx: &ThreadContext,
    object: Word,
    tag: u8,
    slot: usize,
) -> Result<usize, ObjectError> {
    usize::try_from(
        read(ctx, object, slot, tag)?
            .as_fixnum()
            .ok_or(ObjectError::Layout)?,
    )
    .map_err(|_| ObjectError::Layout)
}

fn widetag(ctx: &ThreadContext, object: Word) -> Option<u8> {
    ncl_object::object_widetag(ctx, object)
}

/// Register the reference scanning layouts for Lisp arrays.
///
/// # Errors
///
/// Returns [`ObjectError::Layout`] when a layout has already been registered.
pub fn register_layouts(runtime: &Runtime) -> Result<(), ObjectError> {
    for (tag, layout) in [
        (
            layout::widetag::SPECIALIZED_ARRAY,
            ncl_object::ReferenceLayout {
                reference_words: Vec::new(),
                boxed_from: Some(layout::specialized_array_offset::DATA + 1),
            },
        ),
        (
            layout::widetag::NON_SIMPLE_ARRAY,
            ncl_object::ReferenceLayout {
                reference_words: Vec::new(),
                boxed_from: Some(1),
            },
        ),
    ] {
        runtime.register_layout(tag, layout)?;
    }
    Ok(())
}

fn array_flags(ctx: &ThreadContext, object: Word, rank: usize) -> Result<u64, ObjectError> {
    u64::try_from(
        read(
            ctx,
            object,
            metadata_offset(Rank(rank), MetadataField::Flags),
            layout::widetag::NON_SIMPLE_ARRAY,
        )?
        .as_fixnum()
        .ok_or(ObjectError::Layout)?,
    )
    .map_err(|_| ObjectError::Layout)
}

/// Return an array's element type.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array or malformed layout.
pub fn array_element_type(
    ctx: &ThreadContext,
    object: Word,
) -> Result<ArrayElementType, ObjectError> {
    match widetag(ctx, object) {
        Some(layout::widetag::NON_SIMPLE_ARRAY) => ArrayElementType::from_word(read(
            ctx,
            object,
            layout::array_offset::ELEMENT_TYPE,
            layout::widetag::NON_SIMPLE_ARRAY,
        )?),
        Some(layout::widetag::SPECIALIZED_ARRAY) => specialized_array_element_type(ctx, object),
        Some(layout::widetag::SIMPLE_VECTOR) => Ok(ArrayElementType::T),
        Some(layout::widetag::STRING) => Ok(ArrayElementType::Character),
        _ => Err(ObjectError::TypeError),
    }
}

/// Return an array's displacement target and index offset.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array or malformed layout.
pub fn array_displacement(ctx: &ThreadContext, object: Word) -> Result<(Word, usize), ObjectError> {
    if widetag(ctx, object) != Some(layout::widetag::NON_SIMPLE_ARRAY) {
        return match widetag(ctx, object) {
            Some(
                layout::widetag::SIMPLE_VECTOR
                | layout::widetag::SPECIALIZED_ARRAY
                | layout::widetag::STRING,
            ) => Ok((Word::NIL, 0)),
            _ => Err(ObjectError::TypeError),
        };
    }
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    if array_flags(ctx, object, rank)? & layout::array_offset::FLAG_DISPLACED == 0 {
        return Ok((Word::NIL, 0));
    }
    let target = read(
        ctx,
        object,
        metadata_offset(Rank(rank), MetadataField::Storage),
        layout::widetag::NON_SIMPLE_ARRAY,
    )?;
    let offset = usize::try_from(
        read(
            ctx,
            object,
            metadata_offset(Rank(rank), MetadataField::Offset),
            layout::widetag::NON_SIMPLE_ARRAY,
        )?
        .as_fixnum()
        .ok_or(ObjectError::Layout)?,
    )
    .map_err(|_| ObjectError::Layout)?;
    Ok((target, offset))
}

/// Return whether an array is adjustable.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array or malformed metadata.
pub fn adjustable_array_p(ctx: &ThreadContext, object: Word) -> Result<bool, ObjectError> {
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    Ok(array_flags(ctx, object, rank)? & layout::array_offset::FLAG_ADJUSTABLE != 0)
}

/// Return whether a heap array is simple: not adjustable, without a fill
/// pointer, and not displaced.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array or malformed metadata.
pub fn simple_array_p(ctx: &ThreadContext, object: Word) -> Result<bool, ObjectError> {
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    let expressly_not_simple = layout::array_offset::FLAG_ADJUSTABLE
        | layout::array_offset::FLAG_HAS_FILL_POINTER
        | layout::array_offset::FLAG_DISPLACED;
    Ok(array_flags(ctx, object, rank)? & expressly_not_simple == 0)
}

/// Return whether an array has a fill pointer.
///
/// # Errors
///
/// Returns [`ObjectError`] for a non-array or malformed metadata.
pub fn array_has_fill_pointer_p(ctx: &ThreadContext, object: Word) -> Result<bool, ObjectError> {
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    Ok(array_flags(ctx, object, rank)? & layout::array_offset::FLAG_HAS_FILL_POINTER != 0)
}

/// Return an array's fill pointer.
///
/// # Errors
///
/// Returns [`ObjectError`] for an array without a fill pointer or malformed metadata.
pub fn fill_pointer(ctx: &ThreadContext, object: Word) -> Result<usize, ObjectError> {
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    if !array_has_fill_pointer_p(ctx, object)? {
        return Err(ObjectError::TypeError);
    }
    length(
        ctx,
        object,
        layout::widetag::NON_SIMPLE_ARRAY,
        metadata_offset(Rank(rank), MetadataField::FillPointer),
    )
}

/// Set an array's fill pointer.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid array, value, or malformed metadata.
pub fn set_fill_pointer(
    ctx: &mut ThreadContext,
    object: Word,
    value: usize,
) -> Result<(), ObjectError> {
    let rank = length(ctx, object, layout::widetag::NON_SIMPLE_ARRAY, 1)?;
    if !array_has_fill_pointer_p(ctx, object)? || rank != 1 {
        return Err(ObjectError::TypeError);
    }
    let size = length(
        ctx,
        object,
        layout::widetag::NON_SIMPLE_ARRAY,
        layout::array_offset::DYNAMIC_BASE,
    )?;
    if value > size {
        return Err(ObjectError::TypeError);
    }
    write(
        ctx,
        object,
        metadata_offset(Rank(rank), MetadataField::FillPointer),
        Word::fixnum(i64::try_from(value).map_err(|_| ObjectError::Layout)?),
        layout::widetag::NON_SIMPLE_ARRAY,
    )?;
    Ok(())
}

/// The storage holding row-major `index` of a non-simple array, and its index there.
fn storage_slot(
    ctx: &ThreadContext,
    object: Word,
    rank: usize,
    index: usize,
) -> Result<(Word, usize), ObjectError> {
    let storage = read(
        ctx,
        object,
        metadata_offset(Rank(rank), MetadataField::Storage),
        layout::widetag::NON_SIMPLE_ARRAY,
    )?;
    let offset = length(
        ctx,
        object,
        layout::widetag::NON_SIMPLE_ARRAY,
        metadata_offset(Rank(rank), MetadataField::Offset),
    )?;
    let target = offset.checked_add(index).ok_or(ObjectError::Layout)?;
    Ok((storage, target))
}

/// Read a row-major element from a general array.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid array or out-of-bounds index.
pub fn array_row_major_ref(
    ctx: &ThreadContext,
    object: Word,
    index: usize,
) -> Result<Word, ObjectError> {
    match widetag(ctx, object) {
        Some(layout::widetag::SIMPLE_VECTOR) => return simple_vector_ref(ctx, object, index),
        Some(layout::widetag::SPECIALIZED_ARRAY) => {
            return specialized_array_ref(ctx, object, index);
        }
        Some(layout::widetag::STRING) => {
            return string_ref(ctx, object, index).map(|value| Word::character(u32::from(value)));
        }
        Some(layout::widetag::NON_SIMPLE_ARRAY) => {}
        _ => return Err(ObjectError::TypeError),
    }
    let dimensions = array_dimensions(ctx, object)?;
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    if index >= total {
        return Err(ObjectError::TypeError);
    }
    let (storage, target) = storage_slot(ctx, object, dimensions.len(), index)?;
    array_row_major_ref(ctx, storage, target)
}

fn string_element_set(
    ctx: &mut ThreadContext,
    string: Word,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    let character = value
        .as_character()
        .and_then(char::from_u32)
        .ok_or(ObjectError::TypeError)?;
    string_set(ctx, string, index, character)
}

/// Write a row-major element to a general array.
///
/// # Errors
///
/// Returns [`ObjectError`] for an invalid array or out-of-bounds index.
pub fn array_row_major_set(
    ctx: &mut ThreadContext,
    object: Word,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    match widetag(ctx, object) {
        Some(layout::widetag::SIMPLE_VECTOR) => {
            return simple_vector_set(ctx, object, index, value);
        }
        Some(layout::widetag::SPECIALIZED_ARRAY) => {
            return specialized_array_set(ctx, object, index, value);
        }
        Some(layout::widetag::STRING) => return string_element_set(ctx, object, index, value),
        Some(layout::widetag::NON_SIMPLE_ARRAY) => {}
        _ => return Err(ObjectError::TypeError),
    }
    let dimensions = array_dimensions(ctx, object)?;
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    if index >= total {
        return Err(ObjectError::TypeError);
    }
    validate_element(ctx, array_element_type(ctx, object)?, value)?;
    let (storage, target) = storage_slot(ctx, object, dimensions.len(), index)?;
    array_row_major_set(ctx, storage, target, value)
}

#[cfg(test)]
#[path = "array_coverage_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tests_array_behavior.rs"]
mod behavior_tests;
