//! `#+` and `#-`.

use ncl_reader::ReadError;

use crate::support::Lisp;

/// Bind `*features*` to the list `text` reads as.
fn set_features(lisp: &mut Lisp, text: &str) {
    let features = lisp.read(text).unwrap();
    lisp.set("*FEATURES*", &features);
}

#[test]
fn a_feature_is_tested_by_identity() {
    let mut lisp = Lisp::new();
    set_features(&mut lisp, "(:one common-lisp-user::two :|three|)");
    for (text, shown) in [
        ("(#+one 1 2)", "(1 2)"),
        ("(#-one 1 2)", "(2)"),
        ("(#+two 1 2)", "(2)"),
        ("(#+common-lisp-user::two 1 2)", "(1 2)"),
        ("(#+three 1 2)", "(2)"),
        ("(#+|three| 1 2)", "(1 2)"),
        ("(#+common-lisp 1 2)", "(2)"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn feature_expressions_combine() {
    let mut lisp = Lisp::new();
    set_features(&mut lisp, "(:one :two)");
    for (text, shown) in [
        ("(#+(and) 1)", "(1)"),
        ("(#+(or) 1)", "NIL"),
        ("(#+(and one two) 1)", "(1)"),
        ("(#+(and one none) 1)", "NIL"),
        ("(#+(or none two) 1)", "(1)"),
        ("(#+(not none) 1)", "(1)"),
        ("(#-(:and one (:not none)) 1)", "NIL"),
        ("(#+ one 1 #- one 2)", "(1)"),
        ("(#+none #+one 1 2 3)", "(2 3)"),
        ("(#+none #+none 1 2 3)", "(3)"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn an_unbound_features_variable_leaves_the_runtime_features() {
    let mut lisp = Lisp::new();
    lisp.runtime.add_feature("common-lisp");
    assert_eq!(lisp.shown("(#+common-lisp 1 2)"), Ok("(1 2)".to_owned()));
    assert_eq!(lisp.shown("(#+none-such 1 2)"), Ok("(2)".to_owned()));
}

#[test]
fn the_expression_is_read_in_the_keyword_package_and_the_form_is_not() {
    let mut lisp = Lisp::new();
    set_features(&mut lisp, "(:one)");
    let form = lisp.read("#+one new-symbol").unwrap();
    let home = ncl_object::symbol_package(&lisp.ctx, form.get()).unwrap();
    let user = lisp.runtime.find_package(&lisp.ctx, "COMMON-LISP-USER");
    assert_eq!(Some(home), user);
}

#[test]
fn malformed_feature_expressions_are_errors() {
    let mut lisp = Lisp::new();
    set_features(&mut lisp, "(:one)");
    for text in [
        "#+1 a",
        "#+\"one\" a",
        "#+(1 one) a",
        "#+(xor one) a",
        "#+(not one one) a",
        "#+(and . one) a",
        "#+#1=(and one . #1#) a",
        "#+#1=(not #1#) a",
        "#+",
    ] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::InvalidFeatureExpression),
            "{text}"
        );
    }
    for text in ["#+one", "#-one", "#-one #|", "#+(and one"] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::UnexpectedEof),
            "{text}"
        );
    }
}

#[test]
fn a_features_value_that_is_no_proper_list_is_an_error() {
    let mut lisp = Lisp::new();
    for text in ["7", "(:one . 7)", "#1=(:one . #1#)"] {
        set_features(&mut lisp, text);
        assert!(
            matches!(lisp.read("#+one a"), Err(ReadError::Object(_))),
            "{text}"
        );
    }
}

#[test]
fn a_selected_token_keeps_its_trailing_whitespace_rule() {
    let mut lisp = Lisp::new();
    set_features(&mut lisp, "(:one)");
    for (text, next) in [("#+one ab c", 'c'), ("#+one(a) c", ' ')] {
        let string = lisp.string(text);
        let stream = lisp
            .call("COMMON-LISP", "MAKE-STRING-INPUT-STREAM", &[&string])
            .unwrap();
        lisp.call("COMMON-LISP", "READ", &[&stream]).unwrap();
        let found = lisp.call("COMMON-LISP", "READ-CHAR", &[&stream]).unwrap();
        assert_eq!(
            found.get(),
            ncl_object::Word::character(u32::from(next)),
            "{text}"
        );
    }
}
