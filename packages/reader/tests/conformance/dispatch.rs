//! The remaining dispatch macros.

use ncl_reader::ReadError;

use crate::support::Lisp;

#[test]
fn a_function_quote_reads_the_next_form() {
    let mut lisp = Lisp::new();
    assert_eq!(lisp.shown("#'car"), Ok("(FUNCTION CAR)".to_owned()));
    assert_eq!(
        lisp.shown("#' #|x|# (setf a)"),
        Ok("(FUNCTION (SETF A))".to_owned())
    );
    assert_eq!(lisp.read("#'").err(), Some(ReadError::UnexpectedEof));
}

#[test]
fn an_uninterned_symbol_has_no_package_marker() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("#:abc", "#:ABC"),
        ("#:|a b|c", "#:a bC"),
        ("#:a\\:b", "#:A:B"),
        ("#:|:|", "#::"),
        ("#:123", "#:123"),
        ("#:||", "#:"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
    for (text, name) in [("#:a:b", "a:b"), ("#::a", ":a"), ("#:a:", "a:")] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::InvalidSymbolToken(name.to_owned())),
            "{text}"
        );
    }
}

#[test]
fn an_array_needs_a_rank() {
    let mut lisp = Lisp::new();
    for text in ["#a((1))", "#A 1"] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::ArraySyntax),
            "{text}"
        );
    }
}
