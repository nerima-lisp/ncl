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
        ("(defvar *unset*)", "COMMON-LISP-USER:*UNSET*"),
        ("(boundp '*unset*)", "NIL"),
        (
            "(handler-case *unset* (unbound-variable (c) (cell-error-name c)))",
            "COMMON-LISP-USER:*UNSET*",
        ),
    ])
}

#[test]
fn defvar_without_a_value_still_proclaims_the_variable_special() -> TestResult {
    assert_session(&[
        ("(defvar *unset*)", "COMMON-LISP-USER:*UNSET*"),
        (
            "(defun read-unset () *unset*)",
            "COMMON-LISP-USER:READ-UNSET",
        ),
        ("(let ((*unset* 1)) (read-unset))", "1"),
        ("(boundp '*unset*)", "NIL"),
    ])
}

#[test]
fn defvar_assigns_only_an_unbound_variable_and_only_a_given_value() -> TestResult {
    assert_session(&[
        ("(defvar *later*)", "COMMON-LISP-USER:*LATER*"),
        ("(defvar *later* 2)", "COMMON-LISP-USER:*LATER*"),
        ("*later*", "2"),
        ("(defvar *later*)", "COMMON-LISP-USER:*LATER*"),
        ("*later*", "2"),
        ("(defvar *empty* nil)", "COMMON-LISP-USER:*EMPTY*"),
        ("(boundp '*empty*)", "T"),
    ])
}
