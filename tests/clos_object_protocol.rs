//! End-to-end tests for class lookup, coercion and rejected CLOS operations
//! across object kinds.

#[path = "common/mod.rs"]
mod common;

use std::process::Command;

#[test]
fn audit3_obsolete_instances_are_updated_on_access() {
    assert_eval(
        "(progn
           (defvar *obsolete-updates* 0)
           (defclass obsolete-cell () ((value :initform 42)))
           (defmethod update-instance-for-redefined-class :before
               ((instance obsolete-cell) added discarded plist &rest initargs)
             (declare (ignore instance added discarded plist initargs))
             (incf *obsolete-updates*))
           (let ((cell (make-instance 'obsolete-cell)))
             (make-instances-obsolete 'obsolete-cell)
             (slot-value cell 'value)
             *obsolete-updates*))",
        "1",
    );
}

fn assert_eval(source: &str, expected: &str) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
    command.args(["--eval", source]);
    let output = common::run_command(&mut command);
    assert!(output.status.success(), "{source}: {output:?}");
    assert!(output.stderr.is_empty(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "{source}"
    );
}

const OBJECTS: &str = "(list nil 1 #\\a 'a (cons 1 2) \"s\" (vector 1) #*101
     (make-array '(2 2)) (make-array '(2 2) :element-type 'bit)
     (make-array 3 :adjustable t) (make-array 3 :element-type 'bit :adjustable t)
     (make-array 3 :element-type 'character :adjustable t)
     (make-hash-table) #'car (lambda () 1) *package* *readtable*
     (make-string-output-stream) (expt 2 100) 1/2 1.5d0 #c(1 2))";

#[test]
fn class_of_returns_the_standard_class_of_each_object_kind() {
    assert_eval(
        &format!(
            "(remove t (mapcar (lambda (x name) (eq (class-of x) (find-class name))) {OBJECTS}
                  '(null integer character symbol cons simple-string simple-vector
                    simple-bit-vector array array vector bit-vector string hash-table
                    compiled-function function package readtable string-stream bignum ratio
                    double-float complex)))"
        ),
        "NIL",
    );
}

#[test]
fn every_object_is_of_the_type_that_type_of_returns() {
    // CLHS TYPE-OF: (typep object (type-of object)) is true.
    assert_eval(
        &format!("(remove-if (lambda (x) (typep x (type-of x))) {OBJECTS})"),
        "NIL",
    );
}

#[test]
fn coerce_converts_between_the_standard_representations() {
    assert_eval(
        "(list (coerce '(1 2) 'vector) (coerce #(1 2) 'list) (coerce '(#\\a #\\b) 'string)
               (coerce \"ab\" 'list) (coerce nil 'list) (coerce \"a\" 'character)
               (coerce '(1) 'simple-vector) (coerce '(#\\a) 'simple-base-string))",
        "(#(1 2) (1 2) \"ab\" (#\\a #\\b) NIL #\\a #(1) \"a\")",
    );
    assert_eval(
        "(list (coerce 1/2 'double-float) (coerce 1 'float)
               (= (coerce (expt 2 70) 'double-float) (expt 2 70))
               (funcall (coerce 'car 'function) '(1))
               (funcall (coerce #'car 'compiled-function) '(2)))",
        "(0.5 1.0 T 1 2)",
    );
}

#[test]
fn coerce_rejects_objects_without_the_requested_representation() {
    assert_eval(
        "(mapcar (lambda (x) (handler-case (coerce (car x) (cadr x)) (error () :error)))
                 '((1 function) (no-such-function function) (nil function) (\"ab\" character)
                   (1 character) ((1) string) (1 list) (a double-float) ((1 . 2) vector)))",
        "(:ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR)",
    );
}

#[test]
fn defclass_rejects_malformed_slot_and_class_options() {
    assert_eval(
        "(mapcar (lambda (form)
                   (handler-case (progn (eval form) form) (program-error () :rejected)))
                 '((defclass c () ((1))) (defclass c () ((a :reader)))
                   (defclass c () ((a 1 2))) (defclass c () ((a :bogus 1)))
                   (defclass c () ((a :type t :type t))) (defclass c () (a a))
                   (defclass c () () x) (defclass c () () ()) (defclass c () () (1))
                   (defclass c () () (:bogus)) (defclass c () () (:documentation \"a\")
                                                  (:documentation \"b\"))
                   (defclass c () () (:default-initargs :a))
                   (defclass c () () (:default-initargs :a 1 :a 2))))",
        "(:REJECTED :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED \
         :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}

#[test]
fn class_naming_writers_reject_non_symbols_and_non_classes() {
    assert_eval(
        "(list (handler-case (setf (class-name (find-class 't)) 1) (type-error () :rejected))
               (handler-case (setf (class-name 1) 'x) (type-error () :rejected))
               (handler-case (setf (find-class 1) (find-class 't)) (type-error () :rejected))
               (handler-case (setf (find-class 'x) 5) (type-error () :rejected))
               (handler-case (setf (find-class nil) (find-class 't)) (type-error () :rejected)))",
        "(:REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}

#[test]
fn instance_protocols_reject_non_instances_and_missing_slots() {
    assert_eval(
        "(progn (defclass c () (a))
           (mapcar (lambda (f) (handler-case (funcall f) (error () :error)))
                   (list (lambda () (reinitialize-instance 1))
                         (lambda () (shared-initialize 1 t))
                         (lambda () (initialize-instance 1))
                         (lambda () (make-instance 1))
                         (lambda () (make-instance 'no-such))
                         (lambda () (slot-value 1 'a))
                         (lambda () (slot-value (make-instance 'c) 'z))
                         (lambda () (setf (slot-value (make-instance 'c) 'z) 1))
                         (lambda () (slot-boundp (make-instance 'c) 'z))
                         (lambda () (slot-makunbound (make-instance 'c) 'z)))))",
        "(:ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR)",
    );
}

#[test]
fn inherited_slots_merge_and_reinitialize_by_name() {
    assert_eval(
        "(progn (defclass a () ((x :initarg :x :initform 1) (y :initform 2)))
           (defclass b (a) ())
           (defclass c (a) ())
           (defclass d (b c) ())
           (let ((i (make-instance 'd)))
             (slot-makunbound i 'y)
             (shared-initialize i '(y))
             (reinitialize-instance i :x 3)
             (list (slot-value i 'x) (slot-value i 'y)
                   (slot-exists-p i 'x) (slot-exists-p i 'z))))",
        "(3 2 T NIL)",
    );
}

#[test]
fn type_of_an_instance_follows_the_proper_name_of_its_class() {
    assert_eval(
        "(let* ((c (defclass k () ()))
                (i (make-instance c))
                (named (type-of i)))
           (setf (class-name c) nil)
           (list named (eq (type-of i) c)
                 (not (null (type-of (make-condition 'simple-error))))
                 (eq (class-of c) (find-class 'standard-class))))",
        "(K T T T)",
    );
}

#[test]
fn a_missing_slot_calls_slot_missing_with_the_operation() {
    // CLHS SLOT-MISSING, SLOT-VALUE, SLOT-BOUNDP and SLOT-MAKUNBOUND.
    assert_eval(
        "(let ((calls nil))
           (defclass c () (a))
           (defmethod slot-missing ((class t) (object c) (name t) (operation t)
                                    &optional (new-value nil new-value-p))
             (setq calls (cons (list (eq class (find-class 'c)) name operation
                                     new-value new-value-p)
                               calls))
             (values :primary :ignored))
           (let ((i (make-instance 'c)))
             (list (multiple-value-list (slot-value i 'z))
                   (multiple-value-list (setf (slot-value i 'z) 5))
                   (multiple-value-list (slot-boundp i 'z))
                   (eq (slot-makunbound i 'z) i)
                   (reverse calls))))",
        "((:PRIMARY) (5) (T) T ((T Z SLOT-VALUE NIL NIL) (T Z SETF 5 T) \
         (T Z SLOT-BOUNDP NIL NIL) (T Z SLOT-MAKUNBOUND NIL NIL)))",
    );
}

#[test]
fn slot_boundp_returns_the_primary_value_of_slot_missing_as_a_boolean() {
    assert_eval(
        "(progn (defclass c () ())
           (defmethod slot-missing ((class t) (object c) (name t) (operation t)
                                    &optional new-value)
             (values nil :ignored))
           (multiple-value-list (slot-boundp (make-instance 'c) 'z)))",
        "(NIL)",
    );
}

#[test]
fn the_default_slot_missing_method_signals_an_error() {
    // CLHS SLOT-MISSING.
    assert_eval(
        "(progn (defclass c () ())
           (let ((i (make-instance 'c)))
             (mapcar (lambda (f) (handler-case (funcall f) (error () :signaled)))
                     (list (lambda () (slot-value i 'z))
                           (lambda () (setf (slot-value i 'z) 1))
                           (lambda () (slot-boundp i 'z))
                           (lambda () (slot-makunbound i 'z))))))",
        "(:SIGNALED :SIGNALED :SIGNALED :SIGNALED)",
    );
}
