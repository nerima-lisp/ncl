//! `documentation` accepts a function object.

use ncl_runtime::Runtime;

#[test]
fn a_function_object_has_no_documentation_of_its_own() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(documentation #'car t)", "NIL"),
        ("(documentation #'car 'function)", "NIL"),
        ("(documentation (lambda () 1) t)", "NIL"),
        (
            "(let ((name (gensym))) (eval `(define-modify-macro ,name (&optional (delta 1)) +)) (documentation (macro-function name) 'function))",
            "NIL",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    assert!(runtime.eval("(documentation 1 t)").is_err());
    runtime
        .eval("(setf (get 'broken 'ncl::documentation) 1)")
        .unwrap_or_else(|error| panic!("malformed documentation: {error}"));
    assert!(runtime.eval("(documentation 'broken t)").is_err());
    assert!(runtime.eval("(find-class 'nil)").is_err());
}
