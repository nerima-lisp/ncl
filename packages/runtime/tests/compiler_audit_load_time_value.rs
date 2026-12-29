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

const fn traversal_cases() -> &'static [(&'static str, &'static str)] {
    &[
        ("call argument", "(identity @)"),
        ("lambda call body", "((lambda () @))"),
        ("function lambda body", "(funcall (function (lambda () @)))"),
        ("if test", "(if @ 7 0)"),
        ("if then", "(if t @ 0)"),
        ("if else", "(if nil 0 @)"),
        ("progn", "(progn @)"),
        ("block", "(block b @)"),
        ("return-from", "(block b (return-from b @))"),
        ("tagbody", "(block b (tagbody (return-from b @)))"),
        ("catch tag", "(catch @ (throw 7 7))"),
        ("catch body", "(catch 'tag @)"),
        ("throw tag", "(catch 7 (throw @ 7))"),
        ("throw value", "(catch 'tag (throw 'tag @))"),
        ("unwind protected", "(unwind-protect @ nil)"),
        ("unwind cleanup", "(unwind-protect 7 @)"),
        ("let init", "(let ((x @)) x)"),
        ("let body", "(let ((x 1)) @)"),
        ("let* init", "(let* ((x @)) x)"),
        ("setq", "(let ((x 0)) (setq x @))"),
        ("progv symbols", "(progv (progn @ nil) nil 7)"),
        ("progv values", "(progv nil (list @) 7)"),
        ("progv body", "(progv nil nil @)"),
        (
            "multiple-value-call function",
            "(multiple-value-call (progn @ #'identity) 7)",
        ),
        (
            "multiple-value-call argument",
            "(multiple-value-call #'identity @)",
        ),
        ("multiple-value-prog1 first", "(multiple-value-prog1 @ nil)"),
        ("multiple-value-prog1 rest", "(multiple-value-prog1 7 @)"),
        ("the", "(the integer @)"),
        ("flet definition", "(flet ((f () @)) (f))"),
        ("flet body", "(flet ((f () 1)) @)"),
        ("labels definition", "(labels ((f () @)) (f))"),
        ("labels body", "(labels ((f () 1)) @)"),
        ("locally", "(locally @)"),
        ("macrolet body", "(macrolet () @)"),
        ("symbol-macrolet body", "(symbol-macrolet () @)"),
        ("eval-when", "(eval-when (:execute) @)"),
        (
            "optional default",
            "(funcall (function (lambda (&optional (x @)) x)))",
        ),
        (
            "key default",
            "(funcall (function (lambda (&key (x @)) x)))",
        ),
        ("aux init", "(funcall (function (lambda (&aux (x @)) x)))"),
    ]
}

#[test]
fn load_time_values_are_prepared_in_special_form_subforms() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defparameter *ltv-table-count* 0)")
        .unwrap_or_else(|error| panic!("counter: {error}"));
    for &(name, template) in traversal_cases() {
        let body = template.replace('@', "(load-time-value (progn (incf *ltv-table-count*) 7))");
        let source = format!(
            "(progn (setq *ltv-table-count* 0) (let* ((f (compile nil '(lambda () {body}))) (before *ltv-table-count*) (a (funcall f)) (b (funcall f))) (list before a b *ltv-table-count*)))"
        );
        let result = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(runtime.format_result(result), "(1 7 7 1)", "{name}");
    }
}

#[test]
fn failing_load_time_values_abort_preparation_in_each_subform() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for &(name, template) in traversal_cases() {
        let body = template.replace('@', "(load-time-value (error \"expected failure\"))");
        let source = format!("(compile nil '(lambda () {body}))");
        assert!(runtime.eval(&source).is_err(), "{name}");
    }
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
