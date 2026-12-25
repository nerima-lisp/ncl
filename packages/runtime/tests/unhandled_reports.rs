//! The report that an unhandled condition leaves in the runtime error.

use ncl_runtime::{Runtime, RuntimeError};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn report(runtime: &mut Runtime, source: &str) -> Result<String, Box<dyn std::error::Error>> {
    match runtime.eval(source) {
        Err(RuntimeError::PendingCondition {
            report: Some(report),
            ..
        }) => Ok(report),
        result => Err(format!("{source}: {result:?}").into()),
    }
}

#[test]
fn an_unhandled_condition_is_reported_by_its_function() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(define-condition told (error) ((code :initarg :code :reader told-code)) \
           (:report (lambda (c s) (format s \"code ~A\" (told-code c)))))",
    )?;
    for source in [
        "(error 'told :code 7)",
        "(eval '(error 'told :code 7))",
        "(progn (defmacro told-expander () (error 'told :code 7)) (eval '(told-expander)))",
    ] {
        assert_eq!(report(&mut runtime, source)?, "code 7", "{source}");
    }
    Ok(())
}

#[test]
fn a_function_as_format_control_reports_an_unhandled_condition() -> TestResult {
    let mut runtime = Runtime::new()?;
    for source in [
        "(error (formatter \"bad ~A\") 1)",
        "(cerror \"go on\" (formatter \"bad ~A\") 1)",
        "(eval '(error (formatter \"bad ~A\") 1))",
    ] {
        assert_eq!(report(&mut runtime, source)?, "bad 1", "{source}");
    }
    Ok(())
}

#[test]
fn a_condition_handled_outside_a_nested_evaluation_is_not_reported() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *reports* 0)")?;
    runtime.eval(
        "(define-condition quiet (error) () \
           (:report (lambda (c s) (declare (ignore c s)) (incf *reports*))))",
    )?;
    let reports = runtime.eval(
        "(progn (defmacro quiet-expander () (error 'quiet)) \
                (handler-case (eval '(quiet-expander)) (error () nil)) \
                (handler-case (eval '(error 'quiet)) (error () nil)) \
                *reports*)",
    )?;
    assert_eq!(runtime.format_result(reports), "0");
    Ok(())
}

#[test]
fn a_report_function_that_fails_keeps_the_default_report() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *calls* 0)")?;
    for failure in ["(error \"broken\")", "(car 7)", "(throw 'nowhere nil)"] {
        runtime.eval(&format!(
            "(define-condition fragile (error) () \
               (:report (lambda (c s) (declare (ignore c)) \
                          (if (oddp (incf *calls*)) (write-string \"first\" s) {failure}))))"
        ))?;
        runtime.eval("(setq *calls* 0)")?;
        assert_eq!(
            report(&mut runtime, "(error 'fragile)")?,
            "FRAGILE condition",
            "{failure}"
        );
        let calls = runtime.eval("*calls*")?;
        assert_eq!(runtime.format_result(calls), "2", "{failure}");
        let value = runtime.eval("(+ 20 22)")?;
        assert_eq!(runtime.format_result(value), "42", "{failure}");
    }
    Ok(())
}
