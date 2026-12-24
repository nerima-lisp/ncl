//! `#n=` and `#n#`.

use ncl_arrays::array_row_major_ref;
use ncl_object::{Word, car, cdr, simple_vector_ref};
use ncl_reader::ReadError;

use crate::support::Lisp;

#[test]
fn a_reference_is_the_labelled_object() {
    let mut lisp = Lisp::new();
    let form = lisp.read("(#1=(a) #1# #2=\"s\" #2# #3=x #3#)").unwrap();
    assert_eq!(lisp.show(form.get()), "((A) (A) \"s\" \"s\" X X)");
    let first = car(&lisp.ctx, form.get()).unwrap();
    let rest = cdr(&lisp.ctx, form.get()).unwrap();
    assert_eq!(car(&lisp.ctx, rest), Ok(first));
}

#[test]
fn a_list_may_contain_itself() {
    let mut lisp = Lisp::new();
    let form = lisp.read("#1=(#1# a . #1#)").unwrap();
    assert_eq!(car(&lisp.ctx, form.get()), Ok(form.get()));
    let rest = cdr(&lisp.ctx, form.get()).unwrap();
    assert_eq!(cdr(&lisp.ctx, rest), Ok(form.get()));
}

#[test]
fn a_quoted_reference_is_replaced() {
    let mut lisp = Lisp::new();
    let form = lisp.read("#1=(a '#1#)").unwrap();
    let mut quoted = cdr(&lisp.ctx, form.get()).unwrap();
    quoted = car(&lisp.ctx, quoted).unwrap();
    let argument = cdr(&lisp.ctx, quoted).unwrap();
    assert_eq!(car(&lisp.ctx, argument), Ok(form.get()));
}

#[test]
fn vectors_and_arrays_may_contain_themselves() {
    let mut lisp = Lisp::new();
    let vector = lisp.read("#1=#(a #1# (#1#))").unwrap();
    assert_eq!(
        simple_vector_ref(&lisp.ctx, vector.get(), 1),
        Ok(vector.get())
    );
    let nested = simple_vector_ref(&lisp.ctx, vector.get(), 2).unwrap();
    assert_eq!(car(&lisp.ctx, nested), Ok(vector.get()));
    let array = lisp.read("#1=#2a((a #1#) (\"s\" 1.5))").unwrap();
    assert_eq!(
        array_row_major_ref(&lisp.ctx, array.get(), 1),
        Ok(array.get())
    );
}

#[test]
fn nested_labels_refer_to_each_other() {
    let mut lisp = Lisp::new();
    let outer = lisp.read("#1=(#2=(#1# #2#) #2#)").unwrap();
    let inner = car(&lisp.ctx, outer.get()).unwrap();
    assert_eq!(car(&lisp.ctx, inner), Ok(outer.get()));
    let rest = cdr(&lisp.ctx, inner).unwrap();
    assert_eq!(car(&lisp.ctx, rest), Ok(inner));
    let rest = cdr(&lisp.ctx, outer.get()).unwrap();
    assert_eq!(car(&lisp.ctx, rest), Ok(inner));
}

#[test]
fn a_label_on_a_reference_names_the_finished_form() {
    let mut lisp = Lisp::new();
    let form = lisp.read("(#1=(#2=#1#) #2#)").unwrap();
    let first = car(&lisp.ctx, form.get()).unwrap();
    assert_eq!(car(&lisp.ctx, first), Ok(first));
    let rest = cdr(&lisp.ctx, form.get()).unwrap();
    assert_eq!(car(&lisp.ctx, rest), Ok(first));
}

#[test]
fn syntax_that_needs_a_proper_list_rejects_a_circular_one() {
    let mut lisp = Lisp::new();
    for (text, error) in [
        ("(#1=(a . #1#) #(b . #1#))", ReadError::ArraySyntax),
        ("(#1=(a b c . #1#) #(d e . #1#))", ReadError::ArraySyntax),
        ("(#1=(a . #1#) #s(point . #1#))", ReadError::StructureSyntax),
    ] {
        assert_eq!(lisp.read(text).err(), Some(error), "{text}");
    }
}

#[test]
fn a_label_that_names_nothing_is_an_error() {
    let mut lisp = Lisp::new();
    for text in ["#1#", "#1=#1#", "#1=(#1=a)", "(#1=a #2#)", "#1=#2=#1#"] {
        assert!(
            matches!(lisp.read(text), Err(ReadError::InvalidNumber(_))),
            "{text}"
        );
    }
    for text in ["#1=", "#1=(a", "#1=#|"] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::UnexpectedEof),
            "{text}"
        );
    }
}

#[test]
fn a_long_circular_list_is_closed() {
    let mut lisp = Lisp::new();
    lisp.ctx.set_gc_stress(false);
    let text = format!("#1=({} . #1#)", "a ".repeat(20_000));
    let form = lisp.read(&text).unwrap();
    let mut rest = form.get();
    for _ in 0..20_000 {
        rest = cdr(&lisp.ctx, rest).unwrap();
        assert_ne!(rest, Word::NIL);
    }
    assert_eq!(rest, form.get());
}
