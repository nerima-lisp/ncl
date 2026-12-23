//! Integration tests for MACROEXPAND and MACROEXPAND-1 in the global environment.

use ncl_runtime::Runtime;

fn eval(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    runtime.format_result(value)
}

fn assert_form(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(eval(&mut runtime, source), expected, "{source}");
}

const DEFINITIONS: &str =
    "(progn (defmacro mx-inner (x) (list 'quote x)) (defmacro mx-outer (x) (list 'mx-inner x)) 0)";

fn with_definitions(body: &str) -> String {
    format!("(progn {DEFINITIONS} {body})")
}

#[test]
fn macroexpand_1_expands_one_level_and_reports_it() {
    assert_form(
        &with_definitions("(multiple-value-list (macroexpand-1 '(mx-outer 5)))"),
        "((MX-INNER 5) T)",
    );
}

#[test]
fn macroexpand_expands_until_the_head_is_not_a_macro() {
    assert_form(
        &with_definitions("(multiple-value-list (macroexpand '(mx-outer 5)))"),
        "('5 T)",
    );
}

#[test]
fn builtin_macros_expand() {
    assert_form(
        "(multiple-value-list (macroexpand-1 '(when a b)))",
        "((IF A (PROGN B) NIL) T)",
    );
}

#[test]
fn non_macro_forms_return_unchanged_with_nil() {
    for (form, expected) in [
        ("'(car x)", "((CAR X) NIL)"),
        ("'x", "(X NIL)"),
        ("5", "(5 NIL)"),
        ("'((lambda (x) x) 1)", "(((LAMBDA (X) X) 1) NIL)"),
        ("'(nil)", "((NIL) NIL)"),
    ] {
        for operator in ["macroexpand-1", "macroexpand"] {
            assert_form(
                &format!("(multiple-value-list ({operator} {form}))"),
                expected,
            );
        }
    }
}

#[test]
fn environment_argument_may_be_nil_or_omitted() {
    assert_form(
        &with_definitions(
            "(list (multiple-value-list (macroexpand-1 '(mx-outer 5) nil)) (multiple-value-list (macroexpand '(mx-outer 5) nil)))",
        ),
        "(((MX-INNER 5) T) ('5 T))",
    );
}

#[test]
fn environment_object_passed_to_a_macro_is_accepted() {
    assert_form(
        &with_definitions(
            "(progn (defmacro mx-env (&environment env) (list 'quote (multiple-value-list (macroexpand-1 '(mx-outer 1) env)))) (mx-env))",
        ),
        "((MX-INNER 1) T)",
    );
}

#[test]
fn macroexpand_rejects_wrong_argument_counts() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(macroexpand-1)",
        "(macroexpand)",
        "(macroexpand-1 'x nil nil)",
        "(macroexpand 'x nil nil)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source} should fail");
    }
}

#[test]
fn macro_errors_propagate_from_expansion() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    eval(&mut runtime, "(defmacro mx-bad (x) (car x))");
    assert!(runtime.eval("(macroexpand-1 '(mx-bad 5))").is_err());
    assert!(runtime.eval("(macroexpand '(mx-bad 5))").is_err());
}
