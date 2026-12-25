//! A random state prints as a form that reads as a copy of it (CLHS 22.1.3.10).
use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn a_printed_random_state_reads_as_a_copy() {
    assert_results(&[(
        "(let* ((state (make-random-state t))
                (copy (read-from-string (write-to-string state :readably t :base 16 :radix t))))
           (flet ((draw (state) (loop repeat 20 collect (random 1000000 state))))
             (list (random-state-p copy) (eq state copy) (equal (draw state) (draw copy)))))",
        "(T NIL T)",
    )]);
}

#[test]
fn the_seed_does_not_depend_on_the_read_base() {
    assert_results(&[(
        "(let* ((state (make-random-state t))
                (copy (let ((*read-base* 16)) (read-from-string (prin1-to-string state)))))
           (= (random 1000000 state) (random 1000000 copy)))",
        "T",
    )]);
}

#[test]
fn a_random_state_is_not_readable_without_read_eval() {
    assert_results(&[
        (
            "(let ((state (make-random-state t)) (*read-eval* nil))
               (handler-case (write-to-string state :readably t)
                 (print-not-readable (condition)
                   (eq (print-not-readable-object condition) state))))",
            "T",
        ),
        (
            "(let ((*read-eval* nil)) (stringp (prin1-to-string (make-random-state t))))",
            "T",
        ),
    ]);
}

#[test]
fn a_seed_must_be_a_fixnum() {
    assert_results(&[(
        "(handler-case (ncl-ext::%random-state-from-seed 'seed)
           (type-error (condition) (type-error-datum condition)))",
        "SEED",
    )]);
}

#[test]
fn a_user_class_with_the_same_name_is_not_a_random_state() {
    assert_results(&[
        (
            "(progn (defpackage :rng (:use :cl) (:shadow #:random-state)) nil)",
            "NIL",
        ),
        (
            "(progn (defclass rng::random-state () ((seed :initform 5))) nil)",
            "NIL",
        ),
        (
            "(search \"FROM-SEED\" (prin1-to-string (make-instance 'rng::random-state)))",
            "NIL",
        ),
        (
            "(let ((state (make-random-state t)))
               (random-state-p (read-from-string (write-to-string state :readably t))))",
            "T",
        ),
        (
            "(progn (defclass rng::random-state () ())
                    (stringp (prin1-to-string (make-instance 'rng::random-state))))",
            "T",
        ),
    ]);
}
