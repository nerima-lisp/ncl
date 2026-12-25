//! The table behind `CHAR-NAME` and `NAME-CHAR`.

use ncl_object::{char_name, name_char};

/// `(char-name (code-char code))` in SBCL 2.6.9 for the codes 0 to 159.
const SBCL_NAMES: [&str; 160] = [
    "Nul",
    "Soh",
    "Stx",
    "Etx",
    "Eot",
    "Enq",
    "Ack",
    "Bel",
    "Backspace",
    "Tab",
    "Newline",
    "Vt",
    "Page",
    "Return",
    "So",
    "Si",
    "Dle",
    "Dc1",
    "Dc2",
    "Dc3",
    "Dc4",
    "Nak",
    "Syn",
    "Etb",
    "Can",
    "Em",
    "Sub",
    "Esc",
    "Fs",
    "Gs",
    "Rs",
    "Us",
    "Space",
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
    "Rubout",
    "U80",
    "U81",
    "Break-Permitted",
    "No-Break-Permitted",
    "U84",
    "Next-Line",
    "Start-Selected-Area",
    "End-Selected-Area",
    "Character-Tabulation-Set",
    "Character-Tabulation-With-Justification",
    "Line-Tabulation-Set",
    "Partial-Line-Forward",
    "Partial-Line-Backward",
    "Reverse-Linefeed",
    "Single-Shift-Two",
    "Single-Shift-Three",
    "Device-Control-String",
    "Private-Use-One",
    "Private-Use-Two",
    "Set-Transmit-State",
    "Cancel-Character",
    "Message-Waiting",
    "Start-Guarded-Area",
    "End-Guarded-Area",
    "Start-String",
    "U99",
    "Single-Character-Introducer",
    "Control-Sequence-Introducer",
    "String-Terminator",
    "Operating-System-Command",
    "Privacy-Message",
    "Application-Program-Command",
];

fn named() -> impl Iterator<Item = (char, &'static str)> {
    ('\0'..='\u{ffff}').filter_map(|character| Some((character, char_name(character)?)))
}

#[test]
fn exactly_ascii_and_the_control_characters_are_named() {
    for character in '\0'..='\u{ffff}' {
        assert_eq!(
            char_name(character).is_some(),
            character.is_ascii() || character.is_control(),
            "{character:?}"
        );
    }
}

#[test]
fn every_name_finds_its_character_in_any_case() {
    for (character, name) in named() {
        for spelling in [
            name.to_owned(),
            name.to_ascii_uppercase(),
            name.to_ascii_lowercase(),
        ] {
            assert_eq!(name_char(&spelling), Some(character), "{spelling}");
        }
    }
}

#[test]
fn the_names_are_those_sbcl_prints() {
    let names: Vec<_> = named().map(|(_, name)| name).collect();
    assert_eq!(names, SBCL_NAMES);
}

#[test]
fn alternative_names_find_the_character_they_do_not_name() {
    for (name, character) in [
        ("Null", '\0'),
        ("Bell", '\u{7}'),
        ("Linefeed", '\n'),
        ("Escape", '\u{1b}'),
        ("Altmode", '\u{1b}'),
        ("Delete", '\u{7f}'),
    ] {
        assert_eq!(name_char(name), Some(character), "{name}");
        assert_ne!(char_name(character), Some(name));
    }
}

#[test]
fn other_strings_name_nothing() {
    for name in [
        "",
        "a",
        "Nosuch",
        "Spac",
        "Spaces",
        " Space",
        "EXCLAMATION MARK",
        "LATIN_SMALL_LETTER_E_WITH_ACUTE",
        "ſpace",
    ] {
        assert_eq!(name_char(name), None, "{name:?}");
    }
}
