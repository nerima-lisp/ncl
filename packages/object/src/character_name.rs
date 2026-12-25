//! Character names shared by `CHAR-NAME`, `NAME-CHAR`, the reader and the printer.
//!
//! ASCII graphic characters carry their Unicode names with spaces replaced by
//! underscores, and Space and the control characters the names SBCL gives them.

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
const NON_GRAPHIC_NAMES: [(char, &[&str]); 66] = [
    ('\0', &["Nul", "Null"]),
    ('\u{1}', &["Soh"]),
    ('\u{2}', &["Stx"]),
    ('\u{3}', &["Etx"]),
    ('\u{4}', &["Eot"]),
    ('\u{5}', &["Enq"]),
    ('\u{6}', &["Ack"]),
    ('\u{7}', &["Bel", "Bell"]),
    ('\u{8}', &["Backspace"]),
    ('\t', &["Tab"]),
    ('\n', &["Newline", "Linefeed"]),
    ('\u{b}', &["Vt"]),
    ('\u{c}', &["Page"]),
    ('\r', &["Return"]),
    ('\u{e}', &["So"]),
    ('\u{f}', &["Si"]),
    ('\u{10}', &["Dle"]),
    ('\u{11}', &["Dc1"]),
    ('\u{12}', &["Dc2"]),
    ('\u{13}', &["Dc3"]),
    ('\u{14}', &["Dc4"]),
    ('\u{15}', &["Nak"]),
    ('\u{16}', &["Syn"]),
    ('\u{17}', &["Etb"]),
    ('\u{18}', &["Can"]),
    ('\u{19}', &["Em"]),
    ('\u{1a}', &["Sub"]),
    ('\u{1b}', &["Esc", "Escape", "Altmode"]),
    ('\u{1c}', &["Fs"]),
    ('\u{1d}', &["Gs"]),
    ('\u{1e}', &["Rs"]),
    ('\u{1f}', &["Us"]),
    (' ', &["Space"]),
    ('\u{7f}', &["Rubout", "Delete"]),
    ('\u{80}', &["U80"]),
    ('\u{81}', &["U81"]),
    ('\u{82}', &["Break-Permitted"]),
    ('\u{83}', &["No-Break-Permitted"]),
    ('\u{84}', &["U84"]),
    ('\u{85}', &["Next-Line"]),
    ('\u{86}', &["Start-Selected-Area"]),
    ('\u{87}', &["End-Selected-Area"]),
    ('\u{88}', &["Character-Tabulation-Set"]),
    ('\u{89}', &["Character-Tabulation-With-Justification"]),
    ('\u{8a}', &["Line-Tabulation-Set"]),
    ('\u{8b}', &["Partial-Line-Forward"]),
    ('\u{8c}', &["Partial-Line-Backward"]),
    ('\u{8d}', &["Reverse-Linefeed"]),
    ('\u{8e}', &["Single-Shift-Two"]),
    ('\u{8f}', &["Single-Shift-Three"]),
    ('\u{90}', &["Device-Control-String"]),
    ('\u{91}', &["Private-Use-One"]),
    ('\u{92}', &["Private-Use-Two"]),
    ('\u{93}', &["Set-Transmit-State"]),
    ('\u{94}', &["Cancel-Character"]),
    ('\u{95}', &["Message-Waiting"]),
    ('\u{96}', &["Start-Guarded-Area"]),
    ('\u{97}', &["End-Guarded-Area"]),
    ('\u{98}', &["Start-String"]),
    ('\u{99}', &["U99"]),
    ('\u{9a}', &["Single-Character-Introducer"]),
    ('\u{9b}', &["Control-Sequence-Introducer"]),
    ('\u{9c}', &["String-Terminator"]),
    ('\u{9d}', &["Operating-System-Command"]),
    ('\u{9e}', &["Privacy-Message"]),
    ('\u{9f}', &["Application-Program-Command"]),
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
