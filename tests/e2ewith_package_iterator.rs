//! End-to-end tests for `WITH-PACKAGE-ITERATOR`.

use std::process::Command;

fn eval(source: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", source])
        .output()
        .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

const SETUP: &str = "(progn (defpackage \"WPI-A\" (:use) (:export \"X\" \"Y\")) (defpackage \"WPI-B\" (:use \"WPI-A\")) (intern \"Z\" \"WPI-B\") ";

fn collect(packages: &str, types: &str) -> String {
    eval(&format!(
        "{SETUP}(let ((r nil) (more nil) (sym nil) (acc nil) (pkg nil)) (with-package-iterator (next {packages} {types}) (do () ((progn (multiple-value-setq (more sym acc pkg) (next)) (not more))) (push (list (symbol-name sym) acc (package-name pkg)) r))) (sort r (function string<) :key (function car))))"
    ))
}

#[test]
fn iterator_yields_symbol_accessibility_and_package() {
    assert_eq!(
        collect("\"WPI-B\"", ":internal :external :inherited"),
        "((\"X\" :INHERITED \"WPI-B\") (\"Y\" :INHERITED \"WPI-B\") (\"Z\" :INTERNAL \"WPI-B\"))"
    );
    assert_eq!(
        collect("\"WPI-A\"", ":external"),
        "((\"X\" :EXTERNAL \"WPI-A\") (\"Y\" :EXTERNAL \"WPI-A\"))"
    );
    assert_eq!(
        collect("'(\"WPI-A\" \"WPI-B\")", ":internal"),
        "((\"Z\" :INTERNAL \"WPI-B\"))"
    );
    assert_eq!(collect("nil", ":internal"), "NIL");
}

#[test]
fn nested_iterators_keep_independent_state() {
    assert_eq!(
        eval(&format!(
            "{SETUP}(with-package-iterator (a \"WPI-A\" :external) (with-package-iterator (b \"WPI-B\" :internal) (list (symbol-name (nth-value 1 (a))) (symbol-name (nth-value 1 (b))) (symbol-name (nth-value 1 (a)))))))"
        )),
        "(\"Y\" \"Z\" \"X\")"
    );
}

#[test]
fn invalid_symbol_types_signal_a_program_error() {
    for types in ["", ":bogus"] {
        assert_eq!(
            eval(&format!(
                "{SETUP}(handler-case (with-package-iterator (next \"WPI-A\" {types}) (next)) (program-error () :program-error)))"
            )),
            ":PROGRAM-ERROR"
        );
    }
}
