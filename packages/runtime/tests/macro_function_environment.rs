//! `MACRO-FUNCTION` with its optional environment argument.

use ncl_runtime::Runtime;

fn assert_form(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{source}");
}

const EXPAND_HERE: &str =
    "(defmacro mf-here (name &environment env) (if (macro-function name env) :macro nil))";

#[test]
fn a_nil_environment_is_the_global_environment() {
    assert_form(
        "(progn (defmacro mf-global () 1) (let ((function (macro-function 'mf-global nil))) (list (functionp function) (eq function (macro-function 'mf-global)))))",
        "(T T)",
    );
    assert_form("(macro-function 'car nil)", "NIL");
}

#[test]
fn a_local_macro_is_found_only_through_its_environment() {
    assert_form(
        &format!(
            "(progn {EXPAND_HERE} (eval '(list (macrolet ((mf-local () 1)) (mf-here mf-local)) (mf-here mf-local))))"
        ),
        "(:MACRO NIL)",
    );
}

#[test]
fn a_local_macro_function_expands_its_form() {
    assert_form(
        "(progn (defmacro mf-expand (form &environment env) (list 'quote (funcall (macro-function (car form) env) form env))) (eval '(macrolet ((mf-local (x) (list 'car x))) (mf-expand (mf-local y)))))",
        "(CAR Y)",
    );
}

#[test]
fn a_local_function_hides_a_global_macro() {
    assert_form(
        &format!(
            "(progn {EXPAND_HERE} (defmacro mf-global () 1) (eval '(list (mf-here mf-global) (flet ((mf-global () 2)) (mf-here mf-global)))))"
        ),
        "(:MACRO NIL)",
    );
}

#[test]
fn a_third_argument_is_a_program_error() {
    assert_form(
        "(handler-case (macro-function 'pop nil nil) (program-error () :program-error))",
        ":PROGRAM-ERROR",
    );
}
