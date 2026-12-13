//! Integration tests for condition designator validation.

use ncl_runtime::{Runtime, RuntimeError};

#[test]
fn signal_rejects_invalid_condition_designators() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in ["(signal 42)", "(signal 'ncl-unknown-condition-class)"] {
        let result = runtime.eval(form);
        assert!(
            matches!(result, Err(RuntimeError::PendingCondition { ref report, .. }) if report.as_deref().is_some_and(|text| text.contains(" is not of type "))),
            "{form}: {result:?}"
        );
    }
}

#[test]
fn cerror_rejects_invalid_condition_designator() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime.eval("(cerror \"continue\" 42)");
    assert!(
        matches!(result, Err(RuntimeError::PendingCondition { ref report, .. }) if report.as_deref().is_some_and(|text| text.contains(" is not of type "))),
        "{result:?}"
    );
}

#[test]
fn cerror_signals_a_simple_error_to_handlers() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime.eval("(block done (handler-bind ((simple-error (lambda (condition) (return-from done :caught)))) (cerror \"continue\" \"failure: ~a\" 7)) :missed)")
        .unwrap_or_else(|error| panic!("CERROR handler: {error}"));
    assert_eq!(runtime.format_result(result), ":CAUGHT");
}
