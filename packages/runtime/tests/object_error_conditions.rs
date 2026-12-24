//! Object errors raised by builtins reach Lisp handlers.

use ncl_runtime::Runtime;

#[test]
fn builtin_object_type_errors_reach_handler_case() -> Result<(), Box<dyn std::error::Error>> {
    for source in [
        "(handler-case (make-array -1) (type-error () :caught))",
        "(handler-case (aref 1 0) (type-error () :caught))",
        "(handler-case (+ \"x\" 1) (type-error () :caught))",
    ] {
        let mut runtime = Runtime::new()?;
        let result = runtime.eval(source)?;
        assert_eq!(runtime.format_result(result), ":CAUGHT", "{source}");
    }
    Ok(())
}

#[test]
fn unhandled_arithmetic_type_error_retains_its_condition() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    assert!(matches!(
        runtime.eval("(+ \"x\" 1)"),
        Err(ncl_runtime::RuntimeError::PendingCondition { report: Some(report), .. })
            if report.contains(" is not of type ")
    ));
    Ok(())
}

#[test]
fn unhandled_builtin_object_error_retains_its_condition() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    assert!(matches!(
        runtime.eval("(aref 1 0)"),
        Err(ncl_runtime::RuntimeError::PendingCondition { report: Some(report), .. })
            if report.contains(" is not of type ")
    ));
    Ok(())
}

#[test]
fn handler_case_selects_the_first_matching_clause() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval("(handler-case (car 'a) (type-error () :type) (error () :error))")?;
    assert_eq!(runtime.format_result(result), ":TYPE");
    Ok(())
}

#[test]
fn handler_bind_selects_the_first_matching_clause() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval(
        "(block done (handler-bind ((type-error (lambda (c) (return-from done :type))) (error (lambda (c) (return-from done :error)))) (car 'a)))",
    )?;
    assert_eq!(runtime.format_result(result), ":TYPE");
    Ok(())
}

#[test]
fn handler_bind_expands_or_condition_type_specifiers() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        (
            "(handler-case (car 'a) ((or type-error error) () :or))",
            ":OR",
        ),
        (
            "(handler-case (car 'a) ((or (or type-error) error) () :nested))",
            ":NESTED",
        ),
        (
            "(handler-case (car 'a) ((or error type-error) () :or))",
            ":OR",
        ),
        (
            "(handler-case (car 'a) ((and type-error error) () :compound))",
            ":COMPOUND",
        ),
    ] {
        let result = runtime.eval(source)?;
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
    Ok(())
}

#[test]
fn handler_bind_rejects_malformed_clauses_and_unknown_compound_specifiers()
-> Result<(), Box<dyn std::error::Error>> {
    for source in [
        "(handler-bind ((type-error)) 1)",
        "(handler-bind (type-error) 1)",
        "(handler-bind ((type-error (lambda (c) c) extra)) 1)",
        "(handler-case (car 'a) (17 () :caught))",
    ] {
        let mut runtime = Runtime::new()?;
        assert!(runtime.eval(source).is_err(), "{source}");
    }
    Ok(())
}

#[test]
fn handler_bind_evaluates_handler_expressions_in_clause_order()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval(
        "(let ((log nil)) (handler-bind ((type-error (progn (push 1 log) (function identity))) (error (progn (push 2 log) (function identity)))) (reverse log)))",
    )?;
    assert_eq!(runtime.format_result(result), "(1 2)");
    Ok(())
}

#[test]
fn handler_bind_clause_body_signal_sees_outer_handler() -> Result<(), Box<dyn std::error::Error>> {
    for (source, expected) in [
        (
            "(handler-case (handler-case (error \"x\") (simple-error () (error \"again\")) (error () :sibling)) (error () :outer))",
            ":OUTER",
        ),
        (
            "(handler-case (handler-case (warn \"a\") (warning () (warn \"b\") :done) (condition () :sibling)) (warning () :outer))",
            ":OUTER",
        ),
        (
            "(block done (handler-bind ((error (lambda (c) (return-from done :outer)))) (handler-bind ((error (lambda (c) (error \"again\"))) (error (lambda (c) (return-from done :sibling)))) (error \"x\"))))",
            ":OUTER",
        ),
    ] {
        let mut runtime = Runtime::new()?;
        let result = runtime.eval(source)?;
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
    Ok(())
}

#[test]
fn handler_bind_handler_body_does_not_see_a_newer_handler_group()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval(
        "(block done (handler-bind ((simple-error (lambda (c) (declare (ignore c)) (signal 'type-error) (return-from done :outer)))) (handler-bind ((type-error (lambda (c) (declare (ignore c)) (return-from done :inner)))) (error \"x\"))))",
    )?;
    assert_eq!(runtime.format_result(result), ":OUTER");
    Ok(())
}

#[test]
fn handler_bind_handler_body_sees_a_group_established_there()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval(
        "(block done (handler-bind ((error (lambda (c) (handler-bind ((error (lambda (c) (return-from done :inner)))) (error \"again\"))))) (error \"x\")))",
    )?;
    assert_eq!(runtime.format_result(result), ":INNER");
    Ok(())
}

#[test]
fn restart_case_clause_body_sees_the_handlers_of_the_restart_case_form()
-> Result<(), Box<dyn std::error::Error>> {
    for (source, expected) in [
        (
            "(handler-bind ((error (lambda (c) (invoke-restart 'r))))
               (handler-case (restart-case (error \"x\") (r () (signal 'type-error) :not-caught))
                 (type-error () :inner-caught)))",
            ":INNER-CAUGHT",
        ),
        (
            "(handler-bind ((simple-error (lambda (c) (invoke-restart 'r))))
               (handler-case (restart-case (error \"x\") (r () (car 'a)))
                 (type-error () :inner-caught)))",
            ":INNER-CAUGHT",
        ),
        (
            "(handler-case
                 (handler-bind ((simple-error (lambda (c) (invoke-restart 'r))))
                   (handler-case (restart-case (error \"x\") (r () (error 'type-error :datum 1 :expected-type 'cons)))
                     (type-error () :inner-caught)))
               (error () :outer-caught))",
            ":INNER-CAUGHT",
        ),
        (
            "(let ((n 0))
               (handler-bind ((simple-error (lambda (c) (invoke-restart 'skip))))
                 (dotimes (i 2)
                   (handler-bind ((warning (lambda (w) (incf n) (muffle-warning w))))
                     (restart-case (error \"x\") (skip () (warn \"skipped\"))))))
               n)",
            "2",
        ),
        (
            "(multiple-value-list
               (restart-case (invoke-restart 'second 1 2)
                 (first () :first)
                 (second (a b) (values b a))))",
            "(2 1)",
        ),
    ] {
        let mut runtime = Runtime::new()?;
        let result = runtime.eval(source)?;
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
    Ok(())
}
