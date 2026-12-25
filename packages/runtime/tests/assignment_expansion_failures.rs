//! Errors raised while expanding an assignment or compiling a file reach the caller.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn error_text(runtime: &mut Runtime, source: &str) -> Result<String, Box<dyn std::error::Error>> {
    let error = runtime.eval(source).err().ok_or("an error is expected")?;
    Ok(error.to_string())
}

#[test]
fn a_value_form_that_fails_to_expand_is_not_blamed_on_the_symbol_macro() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defmacro w1-bad () (error \"boom\"))")?;
    let error = error_text(
        &mut runtime,
        "(let ((c (list 1))) (symbol-macrolet ((x (car c))) (setq x (w1-bad))))",
    )?;
    assert!(error.contains("boom"), "{error}");
    assert!(!error.contains("cannot be assigned"), "{error}");
    Ok(())
}

#[test]
fn malformed_parallel_and_multiple_value_assignments_signal_errors() -> TestResult {
    let mut runtime = Runtime::new()?;
    for source in [
        "(macroexpand-1 '(psetq . 1))",
        "(macroexpand-1 '(multiple-value-setq . 1))",
        "(symbol-macrolet ((x 5)) (multiple-value-setq (x) 1))",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
    Ok(())
}

#[test]
fn compile_file_reports_a_bad_pathname_and_a_failing_form() -> TestResult {
    let mut runtime = Runtime::new()?;
    assert!(runtime.compile_file("").is_err());
    let path = std::env::temp_dir().join(format!("ncl-compile-file-{}.lisp", std::process::id()));
    std::fs::write(
        &path,
        "(eval-when (:compile-toplevel) (error \"w1 compile-file\"))\n",
    )?;
    let result = runtime.compile_file(&path);
    std::fs::remove_file(&path)?;
    let error = result.err().ok_or("the form signals an error")?.to_string();
    assert!(error.contains("w1 compile-file"), "{error}");
    Ok(())
}
