//! `SLOT-EXISTS-P`, `SLOT-VALUE` and `WITH-SLOTS` reach the slots of a condition
//! by name.

use ncl_runtime::Runtime;

const SETUP: &str = "(progn \
    (define-condition ncl-base-condition (error) \
      ((left :initarg :left :reader ncl-left) (right :initarg :right :initform 2))) \
    (define-condition ncl-derived-condition (ncl-base-condition) \
      ((extra :initarg :extra :initform 9)) (:report \"derived\")) \
    (defparameter *ncl-condition* (make-condition 'ncl-derived-condition :left 1)))";

fn check(form: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [SETUP, form] {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form} failed: {error}"));
        if form != SETUP {
            assert_eq!(runtime.format_result(value), expected, "{form}");
        }
    }
}

#[test]
fn slot_exists_p_answers_for_own_and_inherited_slots() {
    check(
        "(mapcar (lambda (name) (if (slot-exists-p *ncl-condition* name) t nil)) \
                 '(left right extra missing))",
        "(T T T NIL)",
    );
}

#[test]
fn slot_value_reads_and_writes_a_condition() {
    check(
        "(let ((before (list (slot-value *ncl-condition* 'left) \
                             (slot-value *ncl-condition* 'right) \
                             (slot-value *ncl-condition* 'extra)))) \
           (setf (slot-value *ncl-condition* 'left) 5) \
           (list before (slot-value *ncl-condition* 'left) (ncl-left *ncl-condition*)))",
        "((1 2 9) 5 5)",
    );
}

#[test]
fn with_slots_reads_a_condition_in_a_handler() {
    check(
        "(handler-case (error 'ncl-base-condition :left 3) \
           (ncl-base-condition (c) (with-slots (left right) c (list left right))))",
        "(3 2)",
    );
}

#[test]
fn a_missing_slot_of_a_condition_is_an_error() {
    check(
        "(handler-case (slot-value *ncl-condition* 'missing) (error () 'signaled))",
        "SIGNALED",
    );
}

#[test]
fn an_emptied_slot_of_a_condition_is_unbound() {
    check(
        "(progn \
           (slot-makunbound *ncl-condition* 'left) \
           (list (slot-boundp *ncl-condition* 'left) (slot-boundp *ncl-condition* 'right) \
                 (handler-case (ncl-left *ncl-condition*) \
                   (unbound-slot (c) (list (cell-error-name c) \
                                           (eq (unbound-slot-instance c) *ncl-condition*)))) \
                 (handler-case (slot-value *ncl-condition* 'left) \
                   (unbound-slot (c) (cell-error-name c)))))",
        "(NIL T (LEFT T) LEFT)",
    );
}
