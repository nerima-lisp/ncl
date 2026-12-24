//! End-to-end tests for restart naming, ordering, visibility and association.

use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in cases {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

#[test]
fn restarts_are_listed_innermost_first_and_named_by_symbol()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(restart-case \
               (restart-case (mapcar #'restart-name (subseq (compute-restarts) 0 3)) \
                 (a () 1) (b () 2)) \
               (c () 3))",
            "(A B C)",
        ),
        (
            "(restart-case (invoke-restart 'r) (r () :first) (r () :second))",
            ":FIRST",
        ),
        (
            "(restart-case (eq (restart-name (find-restart 'r)) 'r) (r () nil))",
            "T",
        ),
    ])
}

#[test]
fn restart_functions_apply_tests_and_the_condition_argument()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(restart-case (find-restart 'r) (r () :test (lambda (c) (declare (ignore c)) nil) 1))",
            "NIL",
        ),
        (
            "(progn (defun hidden-restart (c) (declare (ignore c)) nil) \
               (restart-case (find-restart 'r) (r () :test hidden-restart 1)))",
            "NIL",
        ),
        (
            "(list (continue) (use-value 1) (store-value 2))",
            "(NIL NIL NIL)",
        ),
        (
            "(handler-case (abort) (control-error () :control-error))",
            ":CONTROL-ERROR",
        ),
        (
            "(handler-case (muffle-warning) (control-error () :control-error))",
            ":CONTROL-ERROR",
        ),
        (
            "(handler-case (invoke-restart 'absent) (control-error () :control-error))",
            ":CONTROL-ERROR",
        ),
    ])
}

#[test]
fn with_simple_restart_returns_nil_and_t_when_restarted() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(multiple-value-list (with-simple-restart (r \"R\") (invoke-restart 'r)))",
            "(NIL T)",
        ),
        (
            "(multiple-value-list \
               (with-simple-restart (r (formatter \"~a\") 1) (invoke-restart 'r)))",
            "(NIL T)",
        ),
    ])
}

#[test]
fn restart_case_associates_its_restarts_with_the_condition_it_signals()
-> Result<(), Box<dyn std::error::Error>> {
    let probe = |signaller: &str| {
        format!(
            "(let (seen) \
               (progn \
                 (handler-bind ((condition (lambda (c) \
                                  (setq seen (list (not (null (find-restart 'r c))) \
                                                   (not (null (find-restart 'r (make-condition 'error)))))) \
                                  (invoke-restart 'r)))) \
                   (restart-case {signaller} (r () seen)))))"
        )
    };
    let mut runtime = Runtime::new()?;
    for signaller in [
        "(error \"e\")",
        "(signal \"s\")",
        "(warn \"w\")",
        "(cerror \"c\" \"e\")",
    ] {
        let value = runtime.eval(&probe(signaller))?;
        assert_eq!(runtime.format_result(value), "(T NIL)", "{signaller}");
    }
    Ok(())
}

#[test]
fn check_type_and_assert_retest_after_their_restarts() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((x 1) (seen nil)) \
               (handler-bind ((type-error (lambda (c) \
                                (push (type-error-datum c) seen) \
                                (store-value (if (eql (type-error-datum c) 1) 2 :done))))) \
                 (check-type x symbol)) \
               (list x (reverse seen)))",
            "(:DONE (1 2))",
        ),
        (
            "(let ((n 0)) \
               (handler-bind ((error (lambda (c) (declare (ignore c)) (continue)))) \
                 (assert (> (incf n) 2))) \
               n)",
            "3",
        ),
        (
            "(handler-case (check-type 1 symbol) (type-error (c) (type-error-datum c)))",
            "1",
        ),
    ])
}

#[test]
fn check_type_and_assert_leave_an_outer_return_alone() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(block nil (assert (return :early)) :fell-through)",
            ":EARLY",
        ),
        ("(block nil (check-type (return :r) integer) :after)", ":R"),
        (
            "(dolist (x '(1 2) :done) (assert (or (= x 1) (return (list :returned x)))))",
            "(:RETURNED 2)",
        ),
    ])
}

#[test]
fn restart_case_treats_shadowing_functions_and_function_forms_as_written()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn (defpackage :shadowing (:use :cl) (:shadow signal)) t)",
            "T",
        ),
        (
            "(progn (defun shadowing::signal (x) (list :mine x)) t)",
            "T",
        ),
        (
            "(restart-case (shadowing::signal 1) (r () nil))",
            "(:MINE 1)",
        ),
        (
            "(restart-case (invoke-restart 'r) (r () :test #'not 4))",
            "4",
        ),
        (
            "(handler-case \
               (restart-case (find-restart 'r) (r () :test no-such-test 1)) \
               (error () :no-test))",
            ":NO-TEST",
        ),
    ])
}
