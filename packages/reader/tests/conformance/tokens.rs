//! Escapes and constituent traits in tokens and strings.

use ncl_object::Word;
use ncl_reader::ReadError;

use crate::support::Lisp;

/// Give `character` the syntax `from` has in the standard readtable.
fn copy_syntax(lisp: &mut Lisp, character: char, from: char) {
    let character = lisp.root(Word::character(u32::from(character)));
    let from = lisp.root(Word::character(u32::from(from)));
    lisp.call("COMMON-LISP", "SET-SYNTAX-FROM-CHAR", &[&character, &from])
        .unwrap();
}

fn read_from_string(lisp: &mut Lisp, text: &str) -> String {
    let string = lisp.string(text);
    let form = lisp
        .call("COMMON-LISP", "READ-FROM-STRING", &[&string])
        .unwrap_or_else(|error| panic!("{text}: {error}"));
    lisp.show(form.get())
}

#[test]
fn another_character_can_become_an_escape() {
    let mut lisp = Lisp::new();
    copy_syntax(&mut lisp, '!', '\\');
    copy_syntax(&mut lisp, '$', '|');
    for (text, shown) in [
        ("a!bc", "AbC"),
        ("\"a!\"b\"", "\"a\\\"b\""),
        ("$a b$c", "a bC"),
        ("$a!$b$", "a$b"),
        ("$a|b", "aB"),
    ] {
        assert_eq!(read_from_string(&mut lisp, text), shown, "{text}");
    }
}

#[test]
fn a_former_escape_is_an_ordinary_character() {
    let mut lisp = Lisp::new();
    copy_syntax(&mut lisp, '\\', 'a');
    copy_syntax(&mut lisp, '|', 'a');
    assert_eq!(read_from_string(&mut lisp, "a\\b|c"), "A\\B|C");
    assert_eq!(read_from_string(&mut lisp, "\"a\\\""), "\"a\\\\\"");
}

#[test]
fn an_unescaped_invalid_character_is_an_error() {
    let mut lisp = Lisp::new();
    for (text, ch) in [("a\u{8}b", '\u{8}'), ("\u{7f}", '\u{7f}')] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::InvalidConstituent(ch)),
            "{text:?}"
        );
    }
    for text in ["a\\\u{8}", "|A\u{8}|"] {
        assert_eq!(lisp.shown(text), Ok("A\u{8}".to_owned()), "{text:?}");
    }
    assert_eq!(
        ReadError::InvalidConstituent('\u{8}').to_string(),
        "invalid constituent character: \\u{8}"
    );
}

#[test]
fn whitespace_made_constituent_is_still_invalid() {
    let mut lisp = Lisp::new();
    for ch in [' ', '\t', '\n', '\u{c}', '\r'] {
        copy_syntax(&mut lisp, ch, 'a');
        let string = lisp.string(&format!("{ch}"));
        let result = lisp.call("COMMON-LISP", "READ-FROM-STRING", &[&string]);
        assert!(result.is_err(), "{ch:?}");
        assert!(lisp.take_reader_error(), "{ch:?}");
    }
}

#[test]
fn an_unfinished_escape_is_an_end_of_file() {
    let mut lisp = Lisp::new();
    for text in ["\\", "a\\", "|a", "|a\\", "\"a\\"] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::UnexpectedEof),
            "{text}"
        );
    }
}
