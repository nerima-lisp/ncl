//! Character names shared by `CHAR-NAME`, `NAME-CHAR`, the reader and the printer.
//!
//! ASCII graphic characters carry their Unicode names with spaces replaced by
//! underscores, as SBCL spells them.

const FIRST_GRAPHIC: u8 = b'!';

const GRAPHIC_NAMES: [&str; 94] = [
    "EXCLAMATION_MARK",
    "QUOTATION_MARK",
    "NUMBER_SIGN",
    "DOLLAR_SIGN",
    "PERCENT_SIGN",
    "AMPERSAND",
    "APOSTROPHE",
    "LEFT_PARENTHESIS",
    "RIGHT_PARENTHESIS",
    "ASTERISK",
    "PLUS_SIGN",
    "COMMA",
    "HYPHEN-MINUS",
    "FULL_STOP",
    "SOLIDUS",
    "DIGIT_ZERO",
    "DIGIT_ONE",
    "DIGIT_TWO",
    "DIGIT_THREE",
    "DIGIT_FOUR",
    "DIGIT_FIVE",
    "DIGIT_SIX",
    "DIGIT_SEVEN",
    "DIGIT_EIGHT",
    "DIGIT_NINE",
    "COLON",
    "SEMICOLON",
    "LESS-THAN_SIGN",
    "EQUALS_SIGN",
    "GREATER-THAN_SIGN",
    "QUESTION_MARK",
    "COMMERCIAL_AT",
    "LATIN_CAPITAL_LETTER_A",
    "LATIN_CAPITAL_LETTER_B",
    "LATIN_CAPITAL_LETTER_C",
    "LATIN_CAPITAL_LETTER_D",
    "LATIN_CAPITAL_LETTER_E",
    "LATIN_CAPITAL_LETTER_F",
    "LATIN_CAPITAL_LETTER_G",
    "LATIN_CAPITAL_LETTER_H",
    "LATIN_CAPITAL_LETTER_I",
    "LATIN_CAPITAL_LETTER_J",
    "LATIN_CAPITAL_LETTER_K",
    "LATIN_CAPITAL_LETTER_L",
    "LATIN_CAPITAL_LETTER_M",
    "LATIN_CAPITAL_LETTER_N",
    "LATIN_CAPITAL_LETTER_O",
    "LATIN_CAPITAL_LETTER_P",
    "LATIN_CAPITAL_LETTER_Q",
    "LATIN_CAPITAL_LETTER_R",
    "LATIN_CAPITAL_LETTER_S",
    "LATIN_CAPITAL_LETTER_T",
    "LATIN_CAPITAL_LETTER_U",
    "LATIN_CAPITAL_LETTER_V",
    "LATIN_CAPITAL_LETTER_W",
    "LATIN_CAPITAL_LETTER_X",
    "LATIN_CAPITAL_LETTER_Y",
    "LATIN_CAPITAL_LETTER_Z",
    "LEFT_SQUARE_BRACKET",
    "REVERSE_SOLIDUS",
    "RIGHT_SQUARE_BRACKET",
    "CIRCUMFLEX_ACCENT",
    "LOW_LINE",
    "GRAVE_ACCENT",
    "LATIN_SMALL_LETTER_A",
    "LATIN_SMALL_LETTER_B",
    "LATIN_SMALL_LETTER_C",
    "LATIN_SMALL_LETTER_D",
    "LATIN_SMALL_LETTER_E",
    "LATIN_SMALL_LETTER_F",
    "LATIN_SMALL_LETTER_G",
    "LATIN_SMALL_LETTER_H",
    "LATIN_SMALL_LETTER_I",
    "LATIN_SMALL_LETTER_J",
    "LATIN_SMALL_LETTER_K",
    "LATIN_SMALL_LETTER_L",
    "LATIN_SMALL_LETTER_M",
    "LATIN_SMALL_LETTER_N",
    "LATIN_SMALL_LETTER_O",
    "LATIN_SMALL_LETTER_P",
    "LATIN_SMALL_LETTER_Q",
    "LATIN_SMALL_LETTER_R",
    "LATIN_SMALL_LETTER_S",
    "LATIN_SMALL_LETTER_T",
    "LATIN_SMALL_LETTER_U",
    "LATIN_SMALL_LETTER_V",
    "LATIN_SMALL_LETTER_W",
    "LATIN_SMALL_LETTER_X",
    "LATIN_SMALL_LETTER_Y",
    "LATIN_SMALL_LETTER_Z",
    "LEFT_CURLY_BRACKET",
    "VERTICAL_LINE",
    "RIGHT_CURLY_BRACKET",
    "TILDE",
];

/// The first name of each character is the one `CHAR-NAME` returns.
const NON_GRAPHIC_NAMES: [(char, &[&str]); 10] = [
    ('\0', &["Nul", "Null"]),
    ('\u{7}', &["Bel", "Bell"]),
    ('\u{8}', &["Backspace"]),
    ('\t', &["Tab"]),
    ('\n', &["Newline", "Linefeed"]),
    ('\u{c}', &["Page"]),
    ('\r', &["Return"]),
    ('\u{1b}', &["Esc", "Escape", "Altmode"]),
    (' ', &["Space"]),
    ('\u{7f}', &["Rubout", "Delete"]),
];

/// Return the name of `character`, if it has one.
#[must_use]
pub fn char_name(character: char) -> Option<&'static str> {
    u8::try_from(character)
        .ok()
        .and_then(|code| code.checked_sub(FIRST_GRAPHIC))
        .and_then(|index| GRAPHIC_NAMES.get(usize::from(index)).copied())
        .or_else(|| {
            NON_GRAPHIC_NAMES
                .iter()
                .find(|(known, _)| *known == character)
                .and_then(|(_, names)| names.first().copied())
        })
}

/// Return the character called `name`, ignoring ASCII case.
#[must_use]
pub fn name_char(name: &str) -> Option<char> {
    let matches = |candidate: &&str| candidate.eq_ignore_ascii_case(name);
    NON_GRAPHIC_NAMES
        .iter()
        .find(|(_, names)| names.iter().any(matches))
        .map(|(character, _)| *character)
        .or_else(|| {
            (FIRST_GRAPHIC..)
                .zip(GRAPHIC_NAMES)
                .find(|(_, candidate)| matches(candidate))
                .map(|(code, _)| char::from(code))
        })
}
