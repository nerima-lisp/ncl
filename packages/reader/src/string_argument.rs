//! Lisp string arguments, including non-simple character vectors.

use ncl_arrays::{array_element_type, array_has_fill_pointer_p, array_row_major_ref, fill_pointer};
use ncl_object::{
    ArrayElementType, ObjectError, ObjectRef, ThreadContext, Word, array_dimensions,
    classify_object, string_length, string_ref,
};

/// Return the active characters of a string, or `None` when `word` is not a
/// string (CLHS: a vector specialized to a subtype of `character`).
pub fn string_characters(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ObjectError> {
    if matches!(classify_object(ctx, word), ObjectRef::String(_)) {
        return (0..string_length(ctx, word)?)
            .map(|index| string_ref(ctx, word, index))
            .collect::<Result<String, _>>()
            .map(Some);
    }
    if !matches!(
        classify_object(ctx, word),
        ObjectRef::SpecializedArray(_) | ObjectRef::Array(_)
    ) || !matches!(
        array_element_type(ctx, word)?,
        ArrayElementType::Character | ArrayElementType::BaseChar | ArrayElementType::Nil
    ) {
        return Ok(None);
    }
    let dimensions = array_dimensions(ctx, word)?;
    let [capacity] = dimensions.as_slice() else {
        return Ok(None);
    };
    let length = if matches!(classify_object(ctx, word), ObjectRef::Array(_))
        && array_has_fill_pointer_p(ctx, word)?
    {
        fill_pointer(ctx, word)?
    } else {
        *capacity
    };
    (0..length)
        .map(|index| {
            array_row_major_ref(ctx, word, index)?
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<String, _>>()
        .map(Some)
}
