//! Generic-function and initialization boundary behavior.

use ncl_runtime::Runtime;

fn eval(runtime: &mut Runtime, form: &str) -> String {
    let value = runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form}: {error}"));
    runtime.format_result(value)
}

#[test]
fn initialization_method_errors_reach_the_caller() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(progn (defclass ncl-err-init () ()) (defmethod initialize-instance :after ((x ncl-err-init) &key) (error \"init\")) (handler-case (progn (make-instance 'ncl-err-init) nil) (simple-error (c) (string= (simple-condition-format-control c) \"init\"))))",
        "(progn (defclass ncl-err-shared () ()) (defmethod shared-initialize :after ((x ncl-err-shared) names &key) (error \"shared\")) (handler-case (progn (make-instance 'ncl-err-shared) nil) (simple-error (c) (string= (simple-condition-format-control c) \"shared\"))))",
        "(progn (defclass ncl-err-alloc () ()) (defmethod allocate-instance :around ((c (eql (find-class 'ncl-err-alloc))) &key) (error \"allocate\")) (handler-case (progn (make-instance 'ncl-err-alloc) nil) (simple-error (c) (string= (simple-condition-format-control c) \"allocate\"))))",
        "(progn (defclass ncl-err-default () () (:default-initargs :x (error \"default\"))) (handler-case (progn (make-instance 'ncl-err-default) nil) (simple-error (c) (string= (simple-condition-format-control c) \"default\"))))",
    ] {
        assert_eq!(eval(&mut runtime, form), "T", "{form}");
    }
}

#[test]
fn non_applicable_initialization_keyword_is_rejected() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn (defclass ncl-key-class () ()) (defmethod shared-initialize :after ((x ncl-key-class) (names (eql nil)) &key zz) (declare (ignore zz)) nil) (handler-case (progn (make-instance 'ncl-key-class :zz 1) nil) (program-error () t)))";
    assert_eq!(eval(&mut runtime, form), "T");
}

#[test]
fn malformed_generic_lambda_lists_are_rejected() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(handler-case (progn (ensure-generic-function 'ncl-bad-dotted :lambda-list '(a . b)) (eval '(defmethod ncl-bad-dotted ((a t)) a)) (ncl-bad-dotted 1) nil) (error () t))",
        "(handler-case (progn (ensure-generic-function 'ncl-bad-key :lambda-list '(a &key 5)) (eval '(defmethod ncl-bad-key ((a t) &key x) x)) (ncl-bad-key 1 :x 2) nil) (error () t))",
    ] {
        assert_eq!(eval(&mut runtime, form), "T", "{form}");
    }
}

#[test]
fn no_applicable_method_is_called_before_keyword_validation() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn (defgeneric ncl-no-key-match (x &key y)) (defmethod ncl-no-key-match ((x integer) &key y) (list x y)) (defmethod no-applicable-method ((gf t) &rest args) (declare (ignore args)) (if (eq gf #'ncl-no-key-match) :seen :other)) (ncl-no-key-match :not-an-integer :unknown 2))";
    assert_eq!(eval(&mut runtime, form), ":SEEN");
}

#[test]
fn function_keywords_does_not_treat_aux_variables_as_keywords() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn (defgeneric ncl-aux-method (x &key y)) (defmethod ncl-aux-method ((x integer) &key y &aux z) (list x y z)) (multiple-value-list (function-keywords (find-method #'ncl-aux-method nil (list (find-class 'integer))))))";
    assert_eq!(eval(&mut runtime, form), "((:Y) NIL)");
}

#[test]
fn make_instance_calls_a_replaced_allocate_instance_function() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn (defclass ncl-replaced-allocate () ()) (defvar *ncl-allocation-called* nil) (let ((old (symbol-function 'allocate-instance))) (unwind-protect (progn (setf (symbol-function 'allocate-instance) (lambda (&rest args) (declare (ignore args)) (setf *ncl-allocation-called* t) (error \"replacement\"))) (handler-case (make-instance 'ncl-replaced-allocate :extra 1) (error () nil)) *ncl-allocation-called*) (setf (symbol-function 'allocate-instance) old))))";
    assert_eq!(eval(&mut runtime, form), "T");
}
