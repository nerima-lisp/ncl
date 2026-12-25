//! The simple case mapping shared by the character functions, `EQUALP`, and
//! `EQUALP` hash tables.

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

/// `CHAR-UPCASE`: a character has a counterpart only when the pair round-trips.
#[must_use]
pub fn char_upcase(value: char) -> char {
    single(value.to_uppercase())
        .filter(|upper| upper.to_lowercase().eq([value]))
        .unwrap_or(value)
}

/// `CHAR-DOWNCASE`, the inverse of [`char_upcase`].
#[must_use]
pub fn char_downcase(value: char) -> char {
    single(value.to_lowercase())
        .filter(|lower| lower.to_uppercase().eq([value]))
        .unwrap_or(value)
}

/// The code that characters equal under `CHAR-EQUAL` have in common.
#[must_use]
pub fn fold_character_code(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |character| u32::from(char_downcase(character)))
}
