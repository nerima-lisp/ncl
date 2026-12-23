//! CLHS conformance of the control macros.
use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for &(source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn psetq_returns_nil() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((x 1) (y 2)) (list (psetq x y y x) x y))",
            "(NIL 2 1)",
        ),
        ("(psetq)", "NIL"),
    ])
}

#[test]
fn dolist_binds_the_variable_to_nil_for_the_result_form() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        ("(dolist (e '(a b c) e))", "NIL"),
        ("(dolist (e '() (list e 1)))", "(NIL 1)"),
        (
            "(let ((n 0)) (dolist (e '(1 2 3) n) (setq n (+ n e))))",
            "6",
        ),
    ])
}

#[test]
fn prog_and_prog_star_accept_declarations() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(prog ((z 10)) (declare (special z)) (return (symbol-value 'z)))",
            "10",
        ),
        (
            "(prog* ((z 10) (w z)) (declare (special z)) (return (list w (symbol-value 'z))))",
            "(10 10)",
        ),
        ("(prog () (declare) (go end) end (return 1))", "1"),
    ])
}

#[test]
fn nth_value_evaluates_its_index() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(nth-value (+ 1 1) (values 1 2 3))", "3"),
        ("(nth-value 0 (values 1 2))", "1"),
        ("(nth-value 5 (values 1 2))", "NIL"),
        (
            "(let ((order '())) (nth-value (progn (push :n order) 0) (progn (push :form order) 1)) order)",
            "(:FORM :N)",
        ),
    ])
}

#[test]
fn only_case_has_a_default_clause() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(ecase 'otherwise (otherwise 1))", "1"),
        ("(ccase 'otherwise (otherwise 1))", "1"),
        (
            "(handler-case (ecase 2 (otherwise 1)) (type-error () :te))",
            ":TE",
        ),
        (
            "(handler-case (ccase 2 (otherwise 1)) (type-error () :te))",
            ":TE",
        ),
        ("(handler-case (ecase 2 (t 1)) (type-error () :te))", ":TE"),
        ("(ecase 't (t 1))", "1"),
        ("(case 2 (otherwise 1))", "1"),
        ("(case 2 (t 1))", "1"),
        ("(eval (list 'case 2 (list 't 1)))", "1"),
    ])
}

#[test]
fn etypecase_and_ctypecase_signal_type_error() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (etypecase 5 (symbol 1)) (type-error (c) (type-error-datum c)))",
            "5",
        ),
        (
            "(handler-case (ctypecase 5 (symbol 1)) (type-error (c) (type-error-datum c)))",
            "5",
        ),
        (
            "(handler-case (etypecase 5 (symbol 1) (string 2)) (type-error (c) (type-error-expected-type c)))",
            "(OR SYMBOL STRING)",
        ),
    ])
}

#[test]
fn etypecase_survives_moving_collection() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(handler-case (etypecase (list 5) (symbol (list 1)) (string (list 2))) (type-error (c) (type-error-datum c)))",
    )?;
    assert_eq!(runtime.format_result(value), "(5)");
    Ok(())
}
