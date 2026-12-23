//! `DEFVAR` without an initial value (CLHS `DEFVAR`).

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_session(cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    for (form, expected) in cases {
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn defvar_without_a_value_leaves_the_variable_unbound() -> TestResult {
    assert_session(&[
        ("(defvar *unset*)", "*UNSET*"),
        ("(boundp '*unset*)", "NIL"),
        (
            "(handler-case *unset* (unbound-variable (c) (cell-error-name c)))",
            "*UNSET*",
        ),
    ])
}

#[test]
fn defvar_without_a_value_still_proclaims_the_variable_special() -> TestResult {
    assert_session(&[
        ("(defvar *unset*)", "*UNSET*"),
        ("(defun read-unset () *unset*)", "READ-UNSET"),
        ("(let ((*unset* 1)) (read-unset))", "1"),
        ("(boundp '*unset*)", "NIL"),
    ])
}

#[test]
fn defvar_assigns_only_an_unbound_variable_and_only_a_given_value() -> TestResult {
    assert_session(&[
        ("(defvar *later*)", "*LATER*"),
        ("(defvar *later* 2)", "*LATER*"),
        ("*later*", "2"),
        ("(defvar *later*)", "*LATER*"),
        ("*later*", "2"),
        ("(defvar *empty* nil)", "*EMPTY*"),
        ("(boundp '*empty*)", "T"),
    ])
}
