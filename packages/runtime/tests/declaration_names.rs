//! Declarations whose function name or type is not an ordinary symbol.

use ncl_runtime::Runtime;

fn assert_form(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{source}");
}

#[test]
fn a_function_named_nil_accepts_function_declarations() {
    for declaration in [
        "(ftype (function () symbol) nil)",
        "(inline nil)",
        "(notinline nil)",
    ] {
        assert_form(
            &format!("(flet ((nil () 'a)) (declare {declaration}) (nil))"),
            "A",
        );
    }
}

#[test]
fn a_compound_type_abbreviates_a_type_declaration() {
    assert_form("(let ((y 3)) (declare ((integer 0 5) y)) y)", "3");
    assert_form("(let ((y 3)) (declare (t y)) y)", "3");
    assert_form("(functionp (lambda (y) (declare (nil y)) y))", "T");
}

#[test]
fn an_abbreviated_type_that_expands_to_special_declares_a_type() {
    assert_form(
        "(progn (deftype dn-special (n) 'special) (eval '(let ((y 1)) (declare ((dn-special 1) y)) (handler-case (symbol-value 'y) (error () :lexical)))))",
        ":LEXICAL",
    );
}

#[test]
fn a_class_object_is_a_type_in_a_declaration() {
    for class in ["(find-class 'integer)", "(class-of 3)"] {
        for declaration in ["(,class y)", "(type ,class y)"] {
            assert_form(
                &format!("(let ((class {class})) (eval `(let ((y 3)) (declare {declaration}) y)))"),
                "3",
            );
        }
    }
    assert_form(
        "(progn (defclass dn-point () ()) (let ((class (find-class 'dn-point))) (eval `(let ((y (make-instance 'dn-point))) (declare (,class y) (type ,class y)) (eq (class-of y) ,(list 'find-class ''dn-point))))))",
        "T",
    );
}

#[test]
fn a_class_object_that_lost_its_name_is_still_a_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        ("(progn (defpackage :dn-a) (defpackage :dn-b) 0)", "0"),
        (
            "(progn (eval (list 'defstruct (intern \"S\" :dn-a) 'x)) (defparameter *dn-class* (find-class (intern \"S\" :dn-a))) 0)",
            "0",
        ),
        (
            "(progn (eval (list 'defstruct (intern \"S\" :dn-b) 'x)) 0)",
            "0",
        ),
        (
            "(eval `(let ((y 1)) (declare (,*dn-class* y) (type ,*dn-class* y)) y))",
            "1",
        ),
    ] {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("evaluation failed for {form}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}

fn assert_errors(forms: &[&str]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in forms {
        let source = format!("(handler-case (progn (eval {form}) :accepted) (error () :error))");
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
        assert_eq!(runtime.format_result(value), ":ERROR", "{form}");
    }
}

#[test]
fn a_malformed_declaration_is_an_error() {
    let specifiers = [
        "()",
        "1",
        "(1 x)",
        "(type)",
        "(type integer . x)",
        "(type integer 1)",
        "((integer 0 5) 1)",
        "(special 1)",
        "(ftype)",
        "(ftype function)",
        "(ftype function 1)",
        "(inline 1)",
        "(notinline 1)",
        "(dynamic-extent 1)",
        "(ignore 1)",
        "(ignorable 1)",
        "(optimize 1)",
        "(optimize (speed))",
        "(optimize (speed fast))",
        "(optimize (speed -1))",
        "(optimize (speed . 1))",
        "(optimize (1 1))",
    ];
    let forms = specifiers.map(|specifier| format!("'(let ((x 1)) (declare {specifier}) x)"));
    assert_errors(&forms.each_ref().map(String::as_str));
    assert_errors(&["'(let ((x 1)) (declare . 1) x)"]);
}

#[test]
fn a_declaration_with_an_object_that_is_no_datum_is_an_error() {
    assert_errors(&[
        "`(let ((x 1)) (declare (special ,(make-hash-table))) x)",
        "`(let ((x 1)) (declare ((integer 0 5) ,(make-hash-table))) x)",
        "`(let ((x 1)) (declare (,(find-class 'integer) ,(make-hash-table))) x)",
    ]);
}

#[test]
fn a_type_expander_that_fails_rejects_the_declaration() {
    assert_errors(&[
        "'(progn (deftype dn-failing () (error \"no type\")) (eval '(let ((x 1)) (declare (type (dn-failing) x)) x)))",
    ]);
}
