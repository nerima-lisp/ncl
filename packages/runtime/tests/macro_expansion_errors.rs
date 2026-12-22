//! A macro expander that signals reports an error to the caller.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check_error(setup: &str, source: &str) -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(setup)?;
    assert!(runtime.eval(source).is_err(), "{source}");
    Ok(())
}

#[test]
fn a_signaling_macro_function_is_an_error() -> TestResult {
    check_error("(defmacro broken () (car 1))", "(broken)")
}

#[test]
fn a_signaling_deftype_expander_is_an_error() -> TestResult {
    check_error(
        "(deftype broken () (car 1))",
        "(let ((x 1)) (declare (type (broken) x)) x)",
    )
}
