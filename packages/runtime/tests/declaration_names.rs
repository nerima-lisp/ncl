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
