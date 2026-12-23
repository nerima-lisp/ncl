//! End-to-end tests for DEFCLASS slot options and unbound slots.

#[path = "common/mod.rs"]
mod common;

use std::process::Command;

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

#[test]
fn reading_an_unbound_slot_signals_unbound_slot() {
    // CLHS 7.5.3: SLOT-VALUE on an unbound slot calls SLOT-UNBOUND.
    assert_eval(
        "(progn (defclass c () ((a :reader read-a)))
           (let ((i (make-instance 'c)))
             (list (handler-case (slot-value i 'a) (unbound-slot () :signaled))
                   (handler-case (read-a i) (unbound-slot () :signaled))
                   (slot-boundp i 'a))))",
        "(:SIGNALED :SIGNALED NIL)",
    );
}

#[test]
fn a_slot_unbound_method_supplies_the_value() {
    assert_eval(
        "(progn (defclass c () ((a)))
           (defmethod slot-unbound ((class t) (object c) (name t)) (list :missing name))
           (slot-value (make-instance 'c) 'a))",
        "(:MISSING COMMON-LISP-USER:A)",
    );
}

#[test]
fn initforms_are_evaluated_for_each_instance_in_their_environment() {
    assert_eval(
        "(let ((count 0))
           (defclass c () ((a :initform (setq count (+ count 1)) :initarg :a)
                           (b :initform 'quoted)))
           (defclass d (c) ())
           (let ((first (make-instance 'c))
                 (given (make-instance 'c :a 10))
                 (second (make-instance 'd)))
             (list (slot-value first 'a) (slot-value given 'a) (slot-value second 'a)
                   (slot-value second 'b) count)))",
        "(1 10 2 COMMON-LISP-USER:QUOTED 2)",
    );
}

#[test]
fn accessors_and_writers_are_methods_that_store_the_slot() {
    assert_eval(
        "(progn (defclass c () ((a :accessor slot-a :writer write-a)))
           (defclass d () ((a :accessor slot-a)))
           (let ((i (make-instance 'c))
                 (j (make-instance 'd)))
             (setf (slot-a i) 1)
             (setf (slot-a j) 2)
             (let ((before (slot-a i)))
               (write-a 3 i)
               (list before (slot-a i) (slot-a j)))))",
        "(1 3 2)",
    );
}

#[test]
fn defclass_returns_the_class_and_rejects_invalid_definitions() {
    assert_eval(
        "(list (eq (defclass c () ()) (find-class 'c))
           (handler-case (eval '(defclass e1 () (a a))) (program-error () :rejected))
           (handler-case (eval '(defclass e2 () ((a :initform 1 :initform 2))))
             (program-error () :rejected))
           (handler-case (eval '(defclass e3 () ((a :unknown 1))))
             (program-error () :rejected))
           (handler-case (eval '(defclass e4 () () (:default-initargs :x 1 :x 2)))
             (program-error () :rejected))
           (handler-case (eval '(defclass e5 () () (:unknown)))
             (program-error () :rejected)))",
        "(T :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}

#[test]
fn class_names_can_be_reassigned() {
    assert_eval(
        "(let* ((c (defclass k () ()))
                (i (make-instance c))
                (named (type-of i)))
           (setf (class-name c) nil)
           (list named (class-name c) (eq (type-of i) c) (typep i c)))",
        "(COMMON-LISP-USER:K NIL T T)",
    );
    assert_eval(
        "(let ((c (defclass k () ())))
           (setf (find-class 'k) nil)
           (list (find-class 'k nil) (eq (type-of (make-instance c)) c)))",
        "(NIL T)",
    );
}

#[test]
fn a_fill_pointer_vector_keeps_its_vector_class() {
    assert_eval(
        "(list (class-name (class-of (make-array '(3) :element-type 'character :fill-pointer t)))
           (class-name (class-of (make-array '(10) :fill-pointer t :adjustable t))))",
        "(\"STRING\" \"VECTOR\")",
    );
}

#[test]
fn type_of_and_find_class_accept_objects_without_a_named_class() {
    assert_eval(
        "(list (eq (type-of #\\a) 'character)
           (eq (type-of (list 1)) 'cons)
           (find-class (make-symbol \"NOPE\") nil))",
        "(T T NIL)",
    );
}

#[test]
fn a_renamed_structure_class_still_prints_its_instances() {
    assert_eval(
        "(progn (defstruct s)
           (setf (class-name (find-class 's)) 'x)
           (list (class-name (find-class 's))
                 (with-output-to-string (out) (prin1 (make-s) out))))",
        "(COMMON-LISP-USER:X \"#S(S)\")",
    );
}

#[test]
fn setf_find_class_replaces_and_removes_a_structure_class() {
    // CLHS FIND-CLASS: NIL removes the association.
    assert_eval(
        "(progn (defstruct s)
           (setf (find-class 's) nil)
           (find-class 's nil))",
        "NIL",
    );
    assert_eval(
        "(progn (defstruct s)
           (defclass other () ())
           (setf (find-class 's) (find-class 'other))
           (eq (find-class 's) (find-class 'other)))",
        "T",
    );
}

#[test]
fn a_structure_instance_keeps_its_class_when_the_name_is_rebound() {
    assert_eval(
        "(progn (defstruct s)
           (let ((i (make-s)))
             (setf (find-class 's) nil)
             (list (class-name (class-of i))
                   (with-output-to-string (out) (prin1 i out)))))",
        "(COMMON-LISP-USER:S \"#S(S)\")",
    );
    assert_eval(
        "(progn (defstruct s)
           (defclass other () ())
           (let ((i (make-s)))
             (setf (find-class 's) (find-class 'other))
             (class-name (class-of i))))",
        "COMMON-LISP-USER:S",
    );
}

#[test]
fn defclass_redefines_a_removed_structure_name() {
    assert_eval(
        "(progn (defstruct s)
           (setf (find-class 's) nil)
           (defclass s () ())
           (eq (class-of (make-instance 's)) (find-class 's)))",
        "T",
    );
}

#[test]
fn a_class_object_outlives_its_name() {
    // CLHS FIND-CLASS: removing the association leaves the class object usable.
    assert_eval(
        "(progn (defclass k () ())
           (let* ((c (find-class 'k))
                  (i (make-instance c)))
             (setf (find-class 'k) nil)
             (let ((typed (typep i c)))
               (setf (find-class 'k2) c)
               (setf (class-name c) 'z)
               (list typed (eq (find-class 'k2) c) (class-name c)))))",
        "(T T COMMON-LISP-USER:Z)",
    );
}

#[test]
fn subtypep_follows_renamed_and_aliased_classes() {
    assert_eval(
        "(progn (defclass k () ())
           (setf (class-name (find-class 'k)) 'z)
           (multiple-value-list (subtypep 'k 'standard-object)))",
        "(T T)",
    );
    assert_eval(
        "(progn (defclass k () ())
           (setf (find-class 'k2) (find-class 'k))
           (multiple-value-list (subtypep 'k2 'k)))",
        "(T T)",
    );
}

#[test]
fn a_structure_includes_a_structure_whose_name_was_rebound() {
    // CLHS DEFSTRUCT :INCLUDE names a structure, whatever FIND-CLASS now says.
    assert_eval(
        "(progn (defstruct s a)
           (setf (find-class 's) nil)
           (defstruct (c (:include s)))
           (s-a (make-c :a 1)))",
        "1",
    );
    assert_eval(
        "(handler-case (macroexpand-1 '(defstruct (c (:include missing))))
           (type-error () :rejected))",
        ":REJECTED",
    );
    assert_eval(
        "(progn (defstruct s a)
           (defclass other () ())
           (setf (find-class 's) (find-class 'other))
           (defstruct (c (:include s)))
           (s-a (make-c :a 1)))",
        "1",
    );
}
