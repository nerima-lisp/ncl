//! Direct and generic VECTOR-PUSH-EXTEND calls return one value.

use ncl_runtime::Runtime;

#[test]
fn push_extend_returns_one_value_and_preserves_lexical_binding() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(let ((v (make-array 0 :adjustable t :fill-pointer 0))) \
               (list (multiple-value-list (vector-push-extend 'x v)) \
                     (multiple-value-list (funcall #'vector-push-extend 'y v)) \
                     (multiple-value-list (vector-push-extend 'z v 1)) \
                     (coerce v 'list)))",
            "((0) (1) (2) (X Y Z))",
        ),
        (
            "(flet ((vector-push-extend (x v) (values x v))) \
               (multiple-value-list (vector-push-extend 1 2)))",
            "(1 2)",
        ),
        (
            "(handler-case (vector-push-extend 1 nil) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ] {
        let result = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
}

#[test]
fn push_extend_roots_element_during_resize() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let source = "(let ((v (make-array 0 :adjustable t :fill-pointer 0))) \
                    (vector-push-extend (list 1 2 3) v) \
                    (aref v 0))";
    let result = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(result), "(1 2 3)");
}
