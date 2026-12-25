#![expect(clippy::unwrap_used, reason = "Tests assert on reader behavior.")]

//! `#\` followed by a character name.

use ncl_object::{Runtime, ThreadContext, Word, char_name};
use ncl_reader::{ReadError, ReadOptions, read_from_string};

fn read(text: &str) -> Result<Option<Word>, ReadError> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
    read_from_string(&mut ctx, &runtime, text, &options)
}

fn read_all(inputs: impl IntoIterator<Item = (String, char)>) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    for (text, expected) in inputs {
        let options = ReadOptions::standard(&mut ctx, &runtime).unwrap();
        assert_eq!(
            read_from_string(&mut ctx, &runtime, &text, &options),
            Ok(Some(Word::character(u32::from(expected)))),
            "{text:?}"
        );
    }
}

#[test]
fn every_character_name_reads_as_its_character() {
    read_all(
        ('\0'..='\u{ff}')
            .filter_map(|character| Some((character, char_name(character)?)))
            .flat_map(|(character, name)| {
                [
                    (format!("#\\{name}"), character),
                    (format!("#\\{} x", name.to_ascii_lowercase()), character),
                    (format!("#\\{})", name.to_ascii_uppercase()), character),
                ]
            }),
    );
}

#[test]
fn alternative_names_and_single_characters_read() {
    read_all(
        [
            ("#\\Null", '\0'),
            ("#\\Bell", '\u{7}'),
            ("#\\Linefeed", '\n'),
            ("#\\Escape", '\u{1b}'),
            ("#\\Altmode", '\u{1b}'),
            ("#\\Delete", '\u{7f}'),
            ("#\\_", '_'),
            ("#\\u", 'u'),
            ("#\\é", 'é'),
            ("#\\あ", 'あ'),
            ("#\\!", '!'),
        ]
        .map(|(text, character)| (text.to_owned(), character)),
    );
}

#[test]
fn an_unknown_name_is_reported_whole() {
    for (text, name) in [
        ("#\\Nosuch", "Nosuch"),
        ("#\\Spac", "Spac"),
        ("#\\Spaces x", "Spaces"),
        ("#\\a_", "a_"),
        ("#\\LESS_THAN_SIGN)", "LESS_THAN_SIGN"),
        ("#\\No-Break-Permitted-", "No-Break-Permitted-"),
    ] {
        assert_eq!(
            read(text),
            Err(ReadError::UnknownCharacterName(name.to_owned())),
            "{text:?}"
        );
    }
}

#[test]
fn a_missing_character_is_an_error() {
    assert_eq!(read("#\\"), Err(ReadError::InvalidCharacter));
}
