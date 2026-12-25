//! Vectors of every representation.

use super::{
    ArrayElementType, ObjectError, ThreadContext, Word, array_dimensions, array_element_type,
    array_has_fill_pointer_p, fill_pointer, layout, widetag,
};

/// Return the active length of a vector: its fill pointer when it has one.
///
/// # Errors
///
/// Returns [`ObjectError`] for anything but a vector.
pub fn vector_length(ctx: &ThreadContext, object: Word) -> Result<usize, ObjectError> {
    let &[length] = array_dimensions(ctx, object)?.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    if widetag(ctx, object) == Some(layout::widetag::NON_SIMPLE_ARRAY)
        && array_has_fill_pointer_p(ctx, object)?
    {
        return fill_pointer(ctx, object);
    }
    Ok(length)
}

/// Whether `object` is a string: a vector whose element type is a subtype of
/// `character`, which includes `nil`.
#[must_use]
pub fn is_string(ctx: &ThreadContext, object: Word) -> bool {
    matches!(
        array_element_type(ctx, object),
        Ok(ArrayElementType::Character | ArrayElementType::BaseChar | ArrayElementType::Nil)
    ) && array_dimensions(ctx, object).is_ok_and(|dimensions| dimensions.len() == 1)
}
