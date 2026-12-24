//! Commas belong to the backquotes around them (CLHS 2.4.7).

use ncl_object::Word;
use ncl_reader::ReadError;

use crate::support::Lisp;

#[test]
fn a_comma_inside_a_backquote_is_read() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("`,x", "(QUASIQUOTE (UNQUOTE X))"),
        ("`(a ,b)", "(QUASIQUOTE (A (UNQUOTE B)))"),
        ("`(,@x)", "(QUASIQUOTE ((UNQUOTE-SPLICING X)))"),
        ("`(a . ,b)", "(QUASIQUOTE (A UNQUOTE B))"),
        ("`#(,a)", "(QUASIQUOTE #((UNQUOTE A)))"),
        (
            "`(,(a `(,b)))",
            "(QUASIQUOTE ((UNQUOTE (A (QUASIQUOTE ((UNQUOTE B)))))))",
        ),
        (
            "``(,,x)",
            "(QUASIQUOTE (QUASIQUOTE ((UNQUOTE (UNQUOTE X)))))",
        ),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn a_comma_with_no_backquote_left_is_an_error() {
    let mut lisp = Lisp::new();
    for text in [
        ",",
        ",x",
        ",@x",
        ",.x",
        "(a ,b)",
        "#(,a)",
        "',a",
        "`,,x",
        "`(,(a ,b))",
        "(`a ,b)",
        "`(a ,@,b)",
        "(`(,a) ,b)",
    ] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::CommaOutsideBackquote),
            "{text}"
        );
    }
    assert_eq!(
        ReadError::CommaOutsideBackquote.to_string(),
        "comma is not inside a backquote"
    );
}

#[test]
fn a_suppressed_comma_is_skipped() {
    let mut lisp = Lisp::new();
    assert_eq!(lisp.shown("(#+none-such ,a 1)"), Ok("(1)".to_owned()));
    assert_eq!(lisp.shown("(#+none-such (,a ,@b) 1)"), Ok("(1)".to_owned()));
}

#[test]
fn a_failed_backquote_leaves_the_options_at_top_level() {
    let mut lisp = Lisp::new();
    lisp.ctx.set_gc_stress(false);
    let options = ncl_reader::ReadOptions::standard(&mut lisp.ctx, &lisp.runtime).unwrap();
    for (text, error) in [
        ("`(a", ReadError::UnexpectedEof),
        (",a", ReadError::CommaOutsideBackquote),
    ] {
        let result = ncl_reader::read_from_string(&mut lisp.ctx, &lisp.runtime, text, &options);
        assert_eq!(result, Err(error), "{text}");
    }
}

/// Whether `READ` accepts `text` from a stream.
fn read_stream(lisp: &mut Lisp, text: &str, recursive: bool) -> bool {
    let string = lisp.string(text);
    let stream = lisp
        .call("COMMON-LISP", "MAKE-STRING-INPUT-STREAM", &[&string])
        .unwrap();
    let truth = lisp.root(Word::TRUE);
    let nil = lisp.root(Word::NIL);
    let recursive = if recursive { &truth } else { &nil };
    lisp.call("COMMON-LISP", "READ", &[&stream, &truth, &nil, recursive])
        .is_ok()
}

#[test]
fn a_recursive_read_accepts_the_commas_of_an_unseen_backquote() {
    let mut lisp = Lisp::new();
    assert!(read_stream(&mut lisp, ",x", true));
    assert!(!read_stream(&mut lisp, ",x", false));
    assert!(lisp.take_reader_error());
    let closer = lisp.root(Word::character(u32::from(']')));
    for (recursive, accepted) in [(Word::TRUE, true), (Word::NIL, false)] {
        let string = lisp.string(",a ,@b ]");
        let stream = lisp
            .call("COMMON-LISP", "MAKE-STRING-INPUT-STREAM", &[&string])
            .unwrap();
        let recursive = lisp.root(recursive);
        let arguments = [&closer, &stream, &recursive];
        let result = lisp.call("COMMON-LISP", "READ-DELIMITED-LIST", &arguments);
        assert_eq!(result.is_ok(), accepted);
        assert_eq!(lisp.take_reader_error(), !accepted);
    }
}
