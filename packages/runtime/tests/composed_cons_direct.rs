//! Integration tests for directly lowered composed list accessors.

use ncl_runtime::Runtime;

#[test]
fn composed_accessors_preserve_values_errors_and_lexical_calls() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        (
            "(list (caar '((1))) (cadr '(0 2)) (cdar '((3 4))) (cddr '(5 6 7)))",
            "(1 2 (4) (7))",
        ),
        (
            "(list (caar nil) (cadr nil) (cdar nil) (cddr nil))",
            "(NIL NIL NIL NIL)",
        ),
        (
            "(handler-case (cddr '(1 . 2)) (type-error (e) (type-error-datum e)))",
            "2",
        ),
        (
            "(handler-case (caar 2) (type-error (e) (type-error-datum e)))",
            "2",
        ),
        ("(multiple-value-list (cadr '(1 2)))", "(2)"),
        (
            "(flet ((cddr (x) (values x 9))) (multiple-value-list (cddr 3)))",
            "(3 9)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}
