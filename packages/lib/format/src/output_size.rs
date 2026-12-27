//! Admission of output whose length comes from a directive parameter.

use ncl_object::{ObjectError, SizeLimit};
use ncl_printer::PrintError;

use crate::executor::{FormatError, FormatErrorKind};
use crate::model::Directive;

/// The bytes one output character takes in the buffers of this crate.
pub const CHARACTER_BYTES: usize = size_of::<char>();

/// `count` copies of `character`, when `room` admits them.
///
/// A length no string can have, of more than `isize::MAX` UTF-8 bytes, is an
/// invalid parameter. A shorter one that does not fit is a storage failure.
pub fn repeated(
    room: SizeLimit,
    character: char,
    count: usize,
    directive: &Directive,
) -> Result<String, FormatError> {
    if count
        .checked_mul(character.len_utf8())
        .is_none_or(|bytes| isize::try_from(bytes).is_err())
    {
        return Err(FormatError::at(
            directive,
            FormatErrorKind::InvalidParameter,
        ));
    }
    let count = room
        .admit(count, CHARACTER_BYTES)
        .map_err(|error| storage(directive, error))?;
    Ok(std::iter::repeat_n(character, count.get()).collect())
}

/// The error of `directive` when its output is not admitted.
pub const fn storage(directive: &Directive, error: ObjectError) -> FormatError {
    FormatError::at(directive, FormatErrorKind::Print(PrintError::Object(error)))
}
