//! Regression tests for the RT1 external followups.

use ncl_runtime::Runtime;

fn check(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{source}");
}

#[test]
fn call_arguments_limit_is_available_at_read_time() {
    check(
        "(and (integerp call-arguments-limit) (>= call-arguments-limit 50) (>= call-arguments-limit lambda-parameters-limit))",
        "T",
    );
    check(
        "(= #.(min 10000 (1- call-arguments-limit)) (min 10000 (1- call-arguments-limit)))",
        "T",
    );
}

#[test]
fn find_class_accepts_nil_errorp_at_read_time() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let actual = runtime
        .eval("#.(find-class 'symbol nil)")
        .unwrap_or_else(|error| panic!("read-time FIND-CLASS: {error}"));
    let actual = runtime.format_result(actual);
    let expected = runtime
        .eval("(find-class 'symbol)")
        .unwrap_or_else(|error| panic!("FIND-CLASS: {error}"));
    assert_eq!(actual, runtime.format_result(expected));
    check(
        "(eq '#.(find-class 'symbol nil) (find-class 'symbol))",
        "T",
    );
    check("#.(find-class 'rt1-no-such-class nil)", "NIL");
}

#[test]
fn nil_leading_two_element_lists_print_correctly() {
    check("(multiple-value-list (values nil 0))", "(NIL 0)");
    check("'(nil 0)", "(NIL 0)");
    check("'(nil 0 1)", "(NIL 0 1)");
    check("'(0 nil)", "(0 NIL)");
}

#[test]
fn undefined_function_designator_signals() {
    check(
        "(handler-case #'no-such-fn (undefined-function (c) (eq (cell-error-name c) 'no-such-fn)))",
        "T",
    );
}

#[test]
fn fmakunbound_removes_macro_before_setf_definition() {
    check(
        "(defmacro rt1-r2 (x) `(car ,x)) (fmakunbound 'rt1-r2) (defun (setf rt1-r2) (v x) (rplacd x v) v) (let ((c (list 1))) (list (setf (rt1-r2 c) 2) c))",
        "(2 (1 . 2))",
    );
    check(
        "(defmacro rt1-m (x) x) (fmakunbound 'rt1-m) (list (fboundp 'rt1-m) (macro-function 'rt1-m))",
        "(NIL NIL)",
    );
}
