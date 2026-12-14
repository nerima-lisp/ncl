//! MAKE-LIST registration and argument handling.
use ncl_runtime::Runtime;

#[test]
fn make_list_builds_fresh_lists_with_the_requested_element() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(make-list 0)", "NIL"),
        ("(make-list 3)", "(NIL NIL NIL)"),
        ("(make-list 3 :initial-element 7)", "(7 7 7)"),
        (
            "(make-list 2 :initial-element 1 :initial-element 2)",
            "(1 1)",
        ),
        ("(make-list 1 :other 3 :allow-other-keys t)", "(NIL)"),
        ("(make-list 1 'other 3 :allow-other-keys t)", "(NIL)"),
        (
            "(make-list 1 :other 3 :allow-other-keys t :allow-other-keys nil)",
            "(NIL)",
        ),
        (
            "(let ((x (list 1))) (let ((r (make-list 2 :initial-element x))) (eq (car r) (cadr r))))",
            "T",
        ),
    ] {
        let result = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
    for source in [
        "(make-list -1)",
        "(make-list 1 :other 2)",
        "(make-list 1 :initial-element)",
        "(make-list 1 42 2)",
        "(make-list 1 'initial-element 2)",
        "(make-list 1 :other 3 :allow-other-keys nil :allow-other-keys t)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn make_list_keeps_initial_element_live_during_collection() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let source = "(let ((value (list 1 2))) (let ((items (make-list 20 :initial-element value))) (and (eq (car items) value) (eq (car (last items)) value) (equal value '(1 2)))))";
    let result = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(result), "T");
}
