//! `COERCE` and `MAKE-STRING` with string specifiers that carry a length.

use ncl_runtime::Runtime;

#[test]
fn coerce_makes_a_string_of_the_required_length_only() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(mapcar (lambda (type) (coerce '(#\\a #\\b) type))
                     '((string 2) (base-string 2)))",
            "(\"ab\" \"ab\")",
        ),
        (
            "(mapcar (lambda (type)
                       (handler-case (coerce '(#\\a #\\b) type) (type-error () :error)))
                     '((string 3) (simple-string 1)))",
            "(:ERROR :ERROR)",
        ),
        (
            "(handler-case (make-string 1 :element-type '(string 1)) (type-error () :error))",
            ":ERROR",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
