//! `TYPEP`, `SUBTYPEP` and `DEFTYPE` answers that need the whole runtime.

use ncl_runtime::Runtime;

fn assert_all_true(sources: &[&str]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in sources {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), "T", "{source}");
    }
}

#[test]
fn string_operands_of_eql_and_member_compare_by_identity() {
    assert_all_true(&[
        "(let ((s (copy-seq \"abc\"))) (typep s (list 'eql s)))",
        "(let ((s (copy-seq \"abc\"))) (typep s (list 'member 1 s)))",
        "(let ((s (copy-seq \"abc\"))) (subtypep (list 'eql s) (list 'eql s)))",
        "(not (typep (copy-seq \"abc\") (list 'eql (copy-seq \"abc\"))))",
        "(not (typep (copy-seq \"abc\") (list 'member (copy-seq \"abc\"))))",
        "(not (subtypep (list 'eql (copy-seq \"abc\")) (list 'eql (copy-seq \"abc\"))))",
        "(not (subtypep (list 'member (copy-seq \"abc\")) (list 'member (copy-seq \"abc\"))))",
    ]);
}

#[test]
fn a_class_is_atomic_unless_it_holds_conses() {
    assert_all_true(&[
        "(progn (defclass ncl-atomic-probe () ()) t)",
        "(equal '(t t) (multiple-value-list (subtypep 'ncl-atomic-probe 'atom)))",
        "(equal '(t t) (multiple-value-list (subtypep 'condition 'atom)))",
        "(equal '(t t) (multiple-value-list (subtypep 'pathname 'atom)))",
        "(equal '(t t) (multiple-value-list (subtypep 'readtable 'atom)))",
        "(equal '(t t) (multiple-value-list (subtypep (find-class 'symbol) 'atom)))",
        "(equal '(nil t) (multiple-value-list (subtypep (find-class 'cons) 'atom)))",
        "(equal '(nil t) (multiple-value-list (subtypep (find-class 'sequence) 'atom)))",
        "(equal '(nil t) (multiple-value-list (subtypep (find-class 't) 'atom)))",
        "(equal '(nil nil) (multiple-value-list (subtypep 'ncl-no-such-type 'atom)))",
    ]);
}

#[test]
fn deftype_bodies_accept_declarations_and_documentation() {
    assert_all_true(&[
        "(progn (deftype ncl-declared-type () \
                  \"doc\" (declare (optimize speed)) 'integer) \
                t)",
        "(and (typep 1 'ncl-declared-type) (not (typep 'a 'ncl-declared-type)))",
        "(progn (deftype ncl-returning-type (&optional (limit 3)) \
                  (declare (type integer limit)) \
                  (return-from ncl-returning-type (list 'integer 0 limit))) \
                t)",
        "(and (typep 3 'ncl-returning-type) (not (typep 3 '(ncl-returning-type 2))))",
    ]);
}
