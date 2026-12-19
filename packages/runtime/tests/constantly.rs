//! Integration tests for the CONSTANTLY function.
use ncl_runtime::Runtime;

#[test]
fn constantly_is_available_at_startup() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        ("(funcall (constantly 42))", "42"),
        ("(funcall (funcall #'constantly 43) 1)", "43"),
        (
            "(funcall (funcall (symbol-function 'constantly) 44) 1 2 3 4 5 6)",
            "44",
        ),
        ("(funcall (constantly nil) 1 2)", "NIL"),
        ("(multiple-value-list (funcall (constantly 7)))", "(7)"),
        (
            "(let ((a (constantly 1)) (b (constantly 2))) (list (funcall a) (funcall b)))",
            "(1 2)",
        ),
        (
            "(nth-value 1 (find-symbol \"CONSTANTLY\" \"COMMON-LISP\"))",
            ":EXTERNAL",
        ),
    ] {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn constantly_preserves_captured_objects_under_gc() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let* ((value (list 11 22)) (f (constantly value))) (eq value (funcall f 1 2 3 4 5 6)))",
    )?;
    assert_eq!(runtime.format_result(value), "T");
    Ok(())
}
