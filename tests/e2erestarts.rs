//! End-to-end tests for restart naming, ordering, visibility and association.

use ncl_runtime::Runtime;

#[test]
fn audit3_cerror_continue_restart_formats_its_report() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let (report) \
           (handler-bind ((error (lambda (c) \
                            (setq report (princ-to-string (find-restart 'continue c))) \
                            (continue c)))) \
             (cerror \"Retry ~A\" \"failure ~A\" 42)) \
           report)",
            "\"Retry 42\"",
        ),
        (
            "(let ((calls 0) report) \
           (handler-bind ((error (lambda (c) \
                            (let ((restart (find-restart 'continue c))) \
                              (setq report (list calls (princ-to-string restart) calls)) \
                              (continue c))))) \
             (cerror (lambda (stream &rest args) \
                       (incf calls) (apply #'format stream \"Retry ~A\" args)) \
                     \"failure\" 42)) \
           report)",
            "(0 \"Retry 42\" 1)",
        ),
    ])
}

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error}"))?;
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

#[test]
fn a_restart_is_of_type_restart_and_nothing_else_is() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(restart-bind ((r #'(lambda () nil))) \
               (let ((r (find-restart 'r))) \
                 (list (typep r 'restart) (typep r 'vector) (typep r 'condition))))",
            "(T NIL NIL)",
        ),
        (
            "(list (typep 1 'restart) (typep #(1 2) 'restart) \
                   (typep (make-condition 'error) 'restart))",
            "(NIL NIL NIL)",
        ),
        (
            "(restart-case (eq (class-of (find-restart 'r)) (find-class 'restart)) (r () nil))",
            "T",
        ),
        (
            "(handler-case (invoke-restart (make-condition 'error)) \
               (type-error (c) (type-error-expected-type c)))",
            "RESTART",
        ),
    ])
}

#[test]
fn a_restart_prints_its_report_only_without_escaping() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(restart-case (format nil \"~A\" (find-restart 'r)) (r () :report \"A report\"))",
            "\"A report\"",
        ),
        (
            "(flet ((report (s) (format s \"A ~A\" 'report))) \
               (restart-case (princ-to-string (find-restart 'r)) (r () :report report)))",
            "\"A REPORT\"",
        ),
        (
            "(let ((n 0)) \
               (list (restart-bind ((r #'(lambda () nil) \
                                       :report-function \
                                       (progn (incf n) #'(lambda (s) (princ \"bound\" s))))) \
                       (with-output-to-string (s) \
                         (let ((*print-escape* nil)) (format s \"~A\" (find-restart 'r))))) \
                     n))",
            "(\"bound\" 1)",
        ),
        (
            "(restart-case (format nil \"~A ~A\" (find-restart 'r) 'next) \
               (r () :report (lambda (s) (make-list 5000) (gc) (write-string \"moved\" s))))",
            "\"moved NEXT\"",
        ),
        (
            "(restart-case (format nil \"~A\" (find-restart 'r)) (r () nil))",
            "\"R\"",
        ),
        (
            "(restart-case (format nil \"~A\" (list (find-restart 'r) 1)) \
               (r () :report (lambda (s) (princ \"unused\" s))))",
            "\"(R 1)\"",
        ),
        (
            "(restart-case (subseq (prin1-to-string (find-restart 'r)) 0 10) \
               (r () :report \"A report\"))",
            "\"#<RESTART \"",
        ),
        (
            "(restart-case (subseq (princ-to-string (first (compute-restarts))) 0 10) \
               (nil () nil))",
            "\"#<RESTART \"",
        ),
        (
            "(block done \
               (restart-case (princ-to-string (find-restart 'r)) \
                 (r () :report (lambda (s) (declare (ignore s)) (return-from done :left)))))",
            ":LEFT",
        ),
        (
            "(handler-case \
               (restart-case (princ-to-string (find-restart 'r)) \
                 (r () :report (lambda (s) (declare (ignore s)) (error \"no report\")))) \
               (error () :failed))",
            ":FAILED",
        ),
    ])
}

#[test]
fn restart_case_expands_a_macro_form_before_associating_its_restarts()
-> Result<(), Box<dyn std::error::Error>> {
    let probe = |bindings: &str, protected: &str| {
        format!(
            "({bindings} \
               (handler-bind \
                   ((error #'(lambda (c2) (invoke-restart (find-restart 'foo c2))))) \
                 (handler-bind ((error #'(lambda (c) (declare (ignore c)) (error \"Blah\")))) \
                   (restart-case \
                       (restart-case {protected} (foo () :inner)) \
                     (foo () :outer)))))"
        )
    };
    let mut runtime = Runtime::new()?;
    for (bindings, protected) in [
        (
            "macrolet ((m (&rest args) (cons 'error args)))",
            "(m \"Boo!\")",
        ),
        ("symbol-macrolet ((s (error \"Boo!\")))", "s"),
        (
            "macrolet ((m2 (&rest args) (cons 'error args)) \
                       (m (&rest args) (cons 'm2 args)))",
            "(m \"Boo!\")",
        ),
    ] {
        let value = runtime.eval(&probe(bindings, protected))?;
        assert_eq!(runtime.format_result(value), ":OUTER", "{bindings}");
    }
    let nested = "(macrolet ((m2 (&rest args) (cons 'error args))) \
                    (macrolet ((m (&rest args &environment env) \
                                 (macroexpand (cons 'm2 args) env))) \
                      (handler-case \
                          (handler-bind \
                              ((error #'(lambda (c) \
                                          (invoke-restart \
                                            (if (find-restart 'foo (make-condition 'error)) \
                                                'missing \
                                                (find-restart 'foo c)))))) \
                            (restart-case (m \"Boo!\") (foo () :associated))) \
                        (control-error () :unassociated))))";
    let value = runtime.eval(nested)?;
    assert_eq!(runtime.format_result(value), ":ASSOCIATED");
    Ok(())
}

#[test]
fn restart_case_keeps_a_macro_form_that_signals_nothing() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(macrolet ((m (x) `(list ,x))) (restart-case (m 1) (r () nil)))",
            "(1)",
        ),
        (
            "(handler-case (macroexpand '(restart-case (when) (r () nil))) (error () :refused))",
            ":REFUSED",
        ),
    ])
}
