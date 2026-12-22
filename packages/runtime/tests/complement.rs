//! Evaluator tests for `COMPLEMENT`.

use ncl_runtime::Runtime;

#[test]
fn complement_negates_the_primary_value() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        ("(funcall (complement #'null) nil)", "NIL"),
        ("(funcall (complement #'null) 1)", "T"),
        ("(funcall (complement 'eql) 1 2)", "T"),
        ("(funcall (funcall #'complement #'list) 1 2 3 4 5 6)", "NIL"),
        (
            "(multiple-value-list (funcall (complement (lambda () (values nil t)))))",
            "(T)",
        ),
        (
            "(nth-value 1 (find-symbol \"COMPLEMENT\" \"COMMON-LISP\"))",
            ":EXTERNAL",
        ),
    ] {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn complement_preserves_the_captured_function_under_gc() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let* ((key (list 1)) (f (complement (lambda (x) (eq x key))))) (list (funcall f key) (funcall f 2)))",
    )?;
    assert_eq!(runtime.format_result(value), "(NIL T)");
    Ok(())
}
