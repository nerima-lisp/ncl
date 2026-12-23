use ncl_object::{ObjectError, ThreadContext, Word};

use crate::{array_row_major_ref, is_string, vector_length};

/// The active characters of a string, up to its fill pointer when it has one.
/// Returns `None` when `object` is not a string.
///
/// # Errors
///
/// Returns [`ObjectError`] for malformed array metadata or elements.
pub fn string_text(ctx: &ThreadContext, object: Word) -> Result<Option<Vec<char>>, ObjectError> {
    if !is_string(ctx, object) {
        return Ok(None);
    }
    (0..vector_length(ctx, object)?)
        .map(|index| {
            array_row_major_ref(ctx, object, index)?
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}
