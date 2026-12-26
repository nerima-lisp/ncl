//! Forms whose operands reach the less travelled branches of the builtins.

use ncl_runtime::Runtime;

fn check(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in cases {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form} failed: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
}

#[test]
fn a_satisfies_type_beside_a_class_leaves_subtypep_uncertain() {
    check(&[
        ("(progn (defclass ncl-subtype-a () ()) t)", "T"),
        (
            "(multiple-value-list
               (subtypep (list 'or '(satisfies evenp) (find-class 'ncl-subtype-a)) 'integer))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep 'integer (list 'or '(satisfies evenp) (find-class 'ncl-subtype-a))))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep (list 'and '(satisfies evenp) (find-class 'ncl-subtype-a)) 'integer))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep 'integer (list 'and '(satisfies evenp) (find-class 'ncl-subtype-a))))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep '(or (satisfies evenp) ncl-subtype-a) 'integer))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep 'integer '(or (satisfies evenp) ncl-subtype-a)))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep '(and (satisfies evenp) ncl-subtype-a) 'integer))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list
               (subtypep 'integer '(and (satisfies evenp) ncl-subtype-a)))",
            "(NIL NIL)",
        ),
        (
            "(multiple-value-list (subtypep '(or integer symbol) 'atom))",
            "(T T)",
        ),
        (
            "(if (subtypep 'bit (find-class 'ncl-subtype-a)) t nil)",
            "NIL",
        ),
    ]);
}

#[test]
fn nil_names_a_module_and_equal_compares_string_contents() {
    check(&[
        (
            "(progn (provide nil) (if (member \"NIL\" *modules* :test #'string=) t nil))",
            "T",
        ),
        ("(equal (copy-seq \"ab\") (copy-seq \"ab\"))", "T"),
        ("(equal (copy-seq \"ab\") (copy-seq \"aB\"))", "NIL"),
    ]);
}

#[test]
fn malformed_clauses_and_slot_operations_on_a_number_are_refused() {
    let refused = [
        "(macroexpand-1 '(etypecase 1 5))",
        "(macroexpand-1 '(etypecase 1 ()))",
        "(slot-value 5 'a)",
        "(setf (slot-value 5 'a) 1)",
        "(slot-boundp 5 'a)",
        "(slot-makunbound 5 'a)",
    ];
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in refused {
        let form = format!("(handler-case {form} (error () :refused))");
        let value = runtime
            .eval(&form)
            .unwrap_or_else(|error| panic!("{form} failed: {error}"));
        assert_eq!(runtime.format_result(value), ":REFUSED", "{form}");
    }
}
