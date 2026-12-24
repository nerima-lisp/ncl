//! `eql` and `member` type specifiers compare with `eql`.

use ncl_runtime::Runtime;

#[test]
fn numbers_match_by_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (r"(typep (/ 1 3) '(eql 1/3))", "T"),
        (
            r"(let ((h (make-hash-table))) (setf (gethash 1/3 h) :r (gethash #c(1 2) h) :c) (list (gethash (/ 1 3) h) (gethash (complex 1 2) h)))",
            "(:R :C)",
        ),
        (r"(typep (complex 1/2 3) '(eql #c(1/2 3)))", "T"),
        (
            r"(typep (expt 10 30) '(eql 1000000000000000000000000000000))",
            "T",
        ),
        (r"(typep (/ 1 3) '(member a 1/3))", "T"),
        (r"(typep (complex 1/2 4) '(eql #c(1/2 3)))", "NIL"),
        (r"(typep (list 1) '(member (1)))", "NIL"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
