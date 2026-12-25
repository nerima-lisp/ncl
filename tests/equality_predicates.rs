//! CLHS EQUAL and EQUALP over every kind of object they compare by content.

#[path = "common/mod.rs"]
mod common;

use std::process::Command;

fn assert_eval(source: &str, expected: &str) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
    command.args(["--eval", source]);
    let output = common::run_command(&mut command);
    assert!(output.status.success(), "{source}: {output:?}");
    assert!(output.stderr.is_empty(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "{source}"
    );
}

#[test]
fn equal_compares_separately_made_numbers_as_eql_does() {
    assert_eval(
        "(flet ((big (n) (expt 2 n)) (ratio (n d) (/ n d)) (flo (x) (* x 1.0d0)))
           (list (equal (big 80) (big 80))
                 (equal (big 80) (big 81))
                 (equal (big 80) (- (big 80)))
                 (equal (ratio 1 3) (ratio 1 3))
                 (equal (ratio 1 3) (ratio 2 3))
                 (equal (ratio 1 3) (ratio 1 4))
                 (equal (ratio (big 80) 3) (ratio (big 80) 3))
                 (equal (flo 1.5d0) (flo 1.5d0))
                 (equal (flo 1.5d0) (flo 2.5d0))
                 (equal (complex 1 2) (complex 1 2))
                 (equal (complex 1 2) (complex 3 2))
                 (equal (complex 1 2) (complex 1 3))
                 (equal (big 80) (flo 1.5d0))))",
        "(T NIL NIL T NIL NIL T T NIL T NIL NIL NIL)",
    );
}

#[test]
fn equalp_compares_numbers_as_the_equals_sign_does() {
    assert_eval(
        "(flet ((big (n) (expt 2 n)) (flo (x) (* x 1.0d0)))
           (list (equalp (big 80) (big 80))
                 (equalp (big 80) (big 81))
                 (equalp 3 (flo 3.0d0))
                 (equalp 3 (flo 3.5d0))
                 (equalp (complex 1 2) (complex 1 2))
                 (equalp (complex 1 2) (complex (flo 1.0d0) (flo 2.0d0)))
                 (equalp (complex 1 2) (complex 3 2))
                 (equalp (complex 1 2) (complex 1 3))
                 (equalp (complex (flo 2.0d0) (flo 0.0d0)) 2)
                 (equalp 2 (complex (flo 2.0d0) (flo 0.0d0)))
                 (equalp (complex (flo 2.0d0) (flo 1.0d0)) 2)
                 (equalp 3 (complex (flo 2.0d0) (flo 0.0d0)))))",
        "(T NIL T NIL T T NIL NIL T T NIL NIL)",
    );
}

#[test]
fn equalp_compares_hash_tables_by_count_test_and_values() {
    assert_eval(
        "(flet ((table (test &rest pairs)
                  (let ((table (make-hash-table :test test)))
                    (loop for (key value) on pairs by #'cddr
                          do (setf (gethash key table) value))
                    table)))
           (list (equalp (table 'equal \"a\" 1 \"b\" \"x\") (table 'equal \"b\" \"X\" \"a\" 1))
                 (equalp (table 'eql 1 2) (table 'eql 1 3))
                 (equalp (table 'eql 1 2) (table 'eql 4 2))
                 (equalp (table 'eql 1 2) (table 'eql 1 2 3 4))
                 (equalp (table 'eql 1 2) (table 'equal 1 2))
                 (equalp (table 'eql) (table 'eql))
                 (equal (table 'eql) (table 'eql))))",
        "(T NIL NIL NIL NIL T NIL)",
    );
}

#[test]
fn equal_descends_only_into_strings_and_bit_vectors() {
    assert_eval(
        "(flet ((bits (&rest bits)
                  (make-array (length bits) :element-type 'bit :initial-contents bits)))
           (list (equal (bits 1 0 1) (bits 1 0 1))
                 (equal (bits 1 0 1) (bits 1 1 1))
                 (equal (bits 1 0) (bits 1 0 0))
                 (equal (vector 1 2) (vector 1 2))
                 (equal (copy-seq \"ab\") (copy-seq \"ab\"))
                 (equal (copy-seq \"ab\") (copy-seq \"aB\"))
                 (equal (copy-seq \"ab\") (bits 1 0))
                 (equal (make-array '(2 2) :element-type 'bit) (make-array '(2 2) :element-type 'bit))
                 (equal (list 1) 1)))",
        "(T NIL NIL NIL T NIL NIL NIL NIL)",
    );
}

#[test]
fn equalp_compares_arrays_element_by_element_at_one_shape() {
    assert_eval(
        "(list (equalp (make-array '(2 2) :initial-element #\\a) (make-array '(2 2) :initial-element #\\A))
               (equalp (make-array '(2 2) :initial-element 1) (make-array '(2 3) :initial-element 1))
               (equalp (copy-seq \"ab\") (vector #\\A #\\B))
               (equalp (vector 1 2) (vector 1 3))
               (equalp (copy-seq \"ab\") (copy-seq \"abc\"))
               (equalp (vector 1) (list 1))
               (equalp (vector 1) 1))",
        "(T NIL T NIL NIL NIL NIL)",
    );
}
