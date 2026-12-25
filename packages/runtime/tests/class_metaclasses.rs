//! CLHS 4.3.1: STANDARD-OBJECT is a superclass of every other instance of
//! STANDARD-CLASS, and STRUCTURE-OBJECT is an instance of STRUCTURE-CLASS.

use ncl_runtime::Runtime;

fn check(form: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form} failed: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{form}");
}

#[test]
fn standard_classes_inherit_from_standard_object() {
    check(
        "(let ((others nil)) \
           (do-external-symbols (name \"COMMON-LISP\" others) \
             (let ((class (find-class name nil))) \
               (when (and class (typep class 'standard-class) \
                          (not (subtypep class 'standard-object))) \
                 (push name others)))))",
        "NIL",
    );
}

#[test]
fn condition_classes_have_a_metaclass_of_their_own() {
    check(
        "(progn \
           (define-condition ncl-reported (error) ((x :initform 1)) (:report \"reported\")) \
           (define-condition ncl-silent (condition) ()) \
           (mapcar (lambda (name) \
                     (let ((class (find-class name))) \
                       (list (typep class 'class) (typep class 'standard-class) \
                             (typep class 'built-in-class) \
                             (eq (class-of class) (class-of (find-class 'condition)))))) \
                   '(condition error ncl-reported ncl-silent)))",
        "((T NIL NIL T) (T NIL NIL T) (T NIL NIL T) (T NIL NIL T))",
    );
}

#[test]
fn a_user_class_may_be_named_condition_class() {
    check(
        "(progn \
           (defclass condition-class () ((x :initform 3))) \
           (list (slot-value (make-instance 'condition-class) 'x) \
                 (eq (find-class 'condition-class) (class-of (find-class 'error)))))",
        "(3 NIL)",
    );
}

#[test]
fn structure_object_is_a_structure_class() {
    check(
        "(progn \
           (defstruct ncl-shape) \
           (list (typep (find-class 'structure-object) 'structure-class) \
                 (typep (find-class 'ncl-shape) 'structure-class) \
                 (typep (make-ncl-shape) 'structure-object) \
                 (handler-case (progn (eval '(defclass structure-object () ())) 'accepted) \
                   (error () 'signaled)) \
                 (handler-case (progn (eval '(defclass ncl-sub (structure-object) ())) 'accepted) \
                   (error () 'signaled))))",
        "(T T T SIGNALED SIGNALED)",
    );
}

#[test]
fn a_generic_function_is_a_function_and_a_standard_object() {
    check(
        "(progn \
           (defgeneric ncl-generic (x)) \
           (list (typep #'ncl-generic 'function) (typep #'ncl-generic 'standard-object) \
                 (subtypep 'generic-function 'function) \
                 (subtypep 'standard-generic-function 'standard-object) \
                 (typep #'car 'standard-object)))",
        "(T T T T NIL)",
    );
}
