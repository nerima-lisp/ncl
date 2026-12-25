//! `EQUALP` matches the keys of two hash tables with the test of the tables and
//! compares their values with `EQUALP`.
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

/// Whether `EQUALP` holds for tables of `test` with one entry each.
fn compare(test: &str, left: &str, right: &str) -> String {
    format!(
        "(flet ((table (key value)
                  (let ((table (make-hash-table :test '{test})))
                    (setf (gethash key table) value)
                    table)))
           (equalp (table {left}) (table {right})))"
    )
}

#[test]
fn keys_match_by_the_test_of_the_tables() {
    for (test, left, right, expected) in [
        ("equalp", "\"A\" 1", "\"a\" 1", "T"),
        ("equalp", "#\\a 1", "#\\A 1", "T"),
        ("equalp", "0.0 1", "-0.0 1", "T"),
        ("equalp", "\"a\" 1", "\"b\" 1", "NIL"),
        ("equal", "\"a\" 1", "\"a\" 1", "T"),
        ("equal", "\"A\" 1", "\"a\" 1", "NIL"),
        ("eql", "1.5 1", "1.5 1", "T"),
        ("eql", "(list 1) 1", "(list 1) 1", "NIL"),
        ("eq", "(list 1) 1", "(list 1) 1", "NIL"),
        ("eq", "'key 1", "'key 1", "T"),
    ] {
        assert_results(&[(&compare(test, left, right), expected)]);
    }
}

#[test]
fn values_and_table_attributes_are_compared() {
    for (left, right, expected) in [
        ("'key \"X\"", "'key \"x\"", "T"),
        ("'key 1", "'key 2", "NIL"),
    ] {
        assert_results(&[(&compare("eq", left, right), expected)]);
    }
    assert_results(&[
        (
            "(equalp (make-hash-table :test 'eq) (make-hash-table :test 'equal))",
            "NIL",
        ),
        (
            "(let ((table (make-hash-table)))
               (setf (gethash 1 table) 1)
               (equalp table (make-hash-table)))",
            "NIL",
        ),
    ]);
}
