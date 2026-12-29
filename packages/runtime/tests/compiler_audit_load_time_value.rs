//! LOAD-TIME-VALUE evaluation follows the CLHS special operator contract.

use ncl_runtime::Runtime;

#[test]
fn compiled_load_time_value_is_evaluated_at_compile_time_once() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(progn (defparameter *ltv-audit-count* 0) (let* ((f (compile nil '(lambda () (load-time-value (progn (incf *ltv-audit-count*) (list 1)))))) (before *ltv-audit-count*) (a (funcall f)) (b (funcall f))) (list before *ltv-audit-count* (eq a b))))")
        .unwrap_or_else(|error| panic!("compiled load-time-value: {error}"));
    assert_eq!(runtime.format_result(value), "(1 1 T)");
}

#[test]
fn compiled_load_time_value_survives_gc() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime
        .eval("(let* ((f (compile nil '(lambda () (list (load-time-value (list 1)) '(2))))) (a (funcall f)) (b (funcall f))) (list (eq (first a) (first b)) (equal (first a) '(1)) (equal (second b) '(2))))")
        .unwrap_or_else(|error| panic!("load-time-value GC: {error}"));
    assert_eq!(runtime.format_result(value), "(T T T)");
}

#[test]
fn load_time_value_uses_a_null_lexical_environment() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(progn (set 'ltv-global 7) (defmacro ltv-global-macro () 11) (funcall (compile nil '(lambda () (symbol-macrolet ((ltv-global 19)) (macrolet ((ltv-global-macro () 23)) (load-time-value (list ltv-global (ltv-global-macro)))))))))")
        .unwrap_or_else(|error| panic!("null lexical environment: {error}"));
    assert_eq!(runtime.format_result(value), "(7 11)");
}

#[test]
fn load_time_value_is_evaluated_when_fasl_is_loaded() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::env::temp_dir().join(format!("ncl-ltv-audit-{}.lisp", std::process::id()));
    std::fs::write(
        &source,
        "(defun ltv-audit-file () (load-time-value (progn (incf *ltv-file-count*) (list 1))))",
    )?;
    let mut runtime = Runtime::new()?;
    runtime.eval("(defparameter *ltv-file-count* 0)")?;
    let (fasl, failed) = runtime.compile_file(&source)?;
    assert!(!failed);
    let before = runtime.eval("*ltv-file-count*")?;
    assert_eq!(runtime.format_result(before), "0");
    runtime.load_file(&fasl)?;
    let result = runtime.eval(
        "(let ((a (ltv-audit-file)) (b (ltv-audit-file))) (list *ltv-file-count* (eq a b)))",
    )?;
    assert_eq!(runtime.format_result(result), "(1 T)");
    std::fs::remove_file(source)?;
    std::fs::remove_file(fasl)?;
    Ok(())
}
