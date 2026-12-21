//! Integration tests for READTABLE-CASE and its SETF place.
use ncl_runtime::Runtime;

fn check(form: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|e| panic!("{e}"));
    let result = runtime.eval(form).unwrap_or_else(|e| panic!("{form}: {e}"));
    assert_eq!(runtime.format_result(result), expected);
}

#[test]
fn modes_and_copy() {
    check(
        "(let ((a (copy-readtable nil))) (let ((b (copy-readtable a))) (list (readtable-case a) (setf (readtable-case b) :downcase) (readtable-case a) (readtable-case b) (setf (readtable-case b) :preserve) (readtable-case b) (setf (readtable-case b) :invert) (readtable-case b) (setf (readtable-case b) :upcase) (readtable-case b))))",
        "(:UPCASE :DOWNCASE :UPCASE :DOWNCASE :PRESERVE :PRESERVE :INVERT :INVERT :UPCASE :UPCASE)",
    );
}

#[test]
fn evaluation_order_and_errors() {
    check(
        "(let ((r (copy-readtable)) (n 0)) (list (setf (readtable-case (progn (setq n (+ n 1)) r)) (progn (setq n (* n 10)) :invert)) n))",
        "(:INVERT 10)",
    );
    check(
        "(and (handler-case (progn (readtable-case 17) nil) (type-error () t)) (handler-case (progn (setf (readtable-case 17) :upcase) nil) (type-error () t)) (handler-case (progn (setf (readtable-case (copy-readtable)) :bad) nil) (type-error () t)))",
        "T",
    );
}

#[test]
fn reader_observes_each_mode() {
    check(
        "(let ((*readtable* (copy-readtable))) (list (progn (setf (readtable-case *readtable*) :upcase) (symbol-name (read-from-string \"abc\"))) (progn (setf (readtable-case *readtable*) :downcase) (symbol-name (read-from-string \"ABC\"))) (progn (setf (readtable-case *readtable*) :preserve) (symbol-name (read-from-string \"AbC\"))) (progn (setf (readtable-case *readtable*) :invert) (symbol-name (read-from-string \"abc\")))))",
        "(\"ABC\" \"abc\" \"AbC\" \"ABC\")",
    );
}

#[test]
fn minimal_definition() {
    check(
        "(progn (defun printer-setf-probe () (setf (readtable-case *readtable*) :upcase)) (printer-setf-probe))",
        ":UPCASE",
    );
}

#[test]
fn compile_minimal_definition() {
    let source =
        std::env::temp_dir().join(format!("ncl-readtable-case-{}.lisp", std::process::id()));
    std::fs::write(
        &source,
        "(defun printer-setf-probe () (setf (readtable-case *readtable*) :upcase))",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut runtime = Runtime::new().unwrap_or_else(|e| panic!("{e}"));
    let result = runtime.compile_file(&source);
    let fasl = source.with_extension("fasl");
    std::fs::remove_file(&source).unwrap_or_else(|e| panic!("{e}"));
    if fasl.exists() {
        std::fs::remove_file(&fasl).unwrap_or_else(|e| panic!("{e}"));
    }
    result.unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn setf_place_rejects_wrong_arity() {
    check(
        "(and (handler-case (progn (get-setf-expansion (quote (readtable-case))) nil) (type-error () t)) (handler-case (progn (get-setf-expansion (quote (readtable-case a b))) nil) (type-error () t)))",
        "T",
    );
}

#[test]
fn setter_survives_gc_stress() {
    let mut runtime = Runtime::new().unwrap_or_else(|e| panic!("{e}"));
    runtime
        .eval("(defparameter *readtable-case-gc-table* (copy-readtable))")
        .unwrap_or_else(|e| panic!("{e}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let result = runtime.eval("(progn (setf (readtable-case *readtable-case-gc-table*) :invert) (readtable-case *readtable-case-gc-table*))").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(runtime.format_result(result), ":INVERT");
}
