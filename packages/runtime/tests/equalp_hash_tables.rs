//! `EQUALP` matches the keys of two hash tables with the test of the tables and
//! compares their values with `EQUALP`.
use ncl_runtime::Runtime;

const BITS: &str = "(make-array 3 :element-type 'bit :initial-contents '(1 0 1)) 1";
const OTHER_BITS: &str = "(make-array 3 :element-type 'bit :initial-contents '(1 0 0)) 1";
const FILLED: &str =
    "(make-array 2 :element-type 'character :fill-pointer 1 :initial-element #\\a) 1";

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
        ("equal", BITS, BITS, "T"),
        ("equalp", BITS, BITS, "T"),
        ("equal", BITS, OTHER_BITS, "NIL"),
        ("eql", BITS, BITS, "NIL"),
        ("eq", BITS, BITS, "NIL"),
        ("equal", FILLED, "\"a\" 1", "T"),
        ("equalp", FILLED, "\"a\" 1", "T"),
        ("equal", FILLED, "\"b\" 1", "NIL"),
        ("eql", FILLED, FILLED, "NIL"),
    ] {
        assert_results(&[(&compare(test, left, right), expected)]);
    }
}

#[test]
fn a_key_that_the_test_finds_takes_precedence_over_equal_contents() {
    assert_results(&[(
        "(flet ((bits () (make-array 2 :element-type 'bit :initial-element 1)))
           (let ((first (bits)) (second (bits)))
             (flet ((table ()
                      (let ((table (make-hash-table :test 'equal)))
                        (setf (gethash first table) 1)
                        (setf (gethash second table) 2)
                        table)))
               (equalp (table) (table)))))",
        "T",
    )]);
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
