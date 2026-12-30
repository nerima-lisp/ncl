//! Common Lisp displaced arrays require a suitable target array.

use ncl_runtime::Runtime;

#[test]
fn displacement_requires_array_and_sufficient_capacity() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(handler-case (make-array 1 :displaced-to 7) (type-error (c) (type-error-datum c)))",
            "7",
        ),
        (
            "(handler-case (make-array 2 :displaced-to (vector 1)) (error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-case (make-array 1 :displaced-to (vector 1) :displaced-index-offset 1) (error () :caught))",
            ":CAUGHT",
        ),
        (
            "(array-total-size (make-array 0 :displaced-to (vector 1) :displaced-index-offset 1))",
            "0",
        ),
        (
            "(handler-case (make-array 0 :displaced-to (vector 1) :displaced-index-offset 2) (error () :caught))",
            ":CAUGHT",
        ),
        (
            "(let* ((v (vector 4 5)) (a (make-array 1 :displaced-to v :displaced-index-offset 1))) (aref a 0))",
            "5",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
