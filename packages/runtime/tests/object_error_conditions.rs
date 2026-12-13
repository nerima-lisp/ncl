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
