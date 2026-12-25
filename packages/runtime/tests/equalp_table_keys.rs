//! An `EQUALP` table ignores the case of a character key and the sign of a zero.
use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn equalp_tables_find_a_key_by_its_value() {
    assert_results(&[
        (
            "(let ((table (make-hash-table :test 'equalp)))
               (setf (gethash 0.0 table) 1 (gethash #\\a table) 2 (gethash '(-0.0 #\\b) table) 3
                     (gethash #c(0.0 1.0) table) 4)
               (list (gethash -0.0 table) (gethash #\\A table) (gethash '(0.0 #\\B) table)
                     (gethash #c(-0.0 1.0) table) (hash-table-count table)))",
            "(1 2 3 4 4)",
        ),
        (
            "(let ((table (make-hash-table :test 'equalp)))
               (setf (gethash #\\a table) 1 (gethash 1.0 table) 2)
               (list (gethash #\\b table) (gethash -1.0 table) (gethash 97 table)))",
            "(NIL NIL NIL)",
        ),
    ]);
}

#[test]
fn eql_and_equal_tables_keep_zeros_and_cases_apart() {
    assert_results(&[(
        "(mapcar (lambda (test)
                   (let ((table (make-hash-table :test test)))
                     (setf (gethash 0.0 table) 1 (gethash #\\a table) 2)
                     (list (gethash 0.0 table) (gethash -0.0 table) (gethash #\\A table))))
                 '(eql equal))",
        "((1 NIL NIL) (1 NIL NIL))",
    )]);
}
