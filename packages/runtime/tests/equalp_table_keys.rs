//! An `EQUALP` table ignores the case of its character and string keys, as the
//! function `EQUALP` does, and the sign of a zero.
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
fn equalp_tables_fold_the_sign_of_a_zero_and_character_case() {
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

#[test]
fn case_folding_is_the_same_for_tables_equalp_and_char_equal() {
    assert_results(&[
        (
            "(let ((table (make-hash-table :test 'equalp)))
               (setf (gethash #\\é table) 1 (gethash \"é\" table) 2 (gethash '(#\\é) table) 3)
               (list (gethash #\\É table) (gethash \"É\" table) (gethash '(#\\É) table)
                     (hash-table-count table)))",
            "(1 2 3 3)",
        ),
        (
            "(list (equalp #\\é #\\É) (equalp \"é\" \"É\") (equalp (vector #\\é) \"É\") (equal #\\é #\\É))",
            "(T T T NIL)",
        ),
        (
            "(let* ((codes '(65 97 107 223 233 201 304 305 8490 7838 931 962 963 66560 66600))
                    (characters (mapcar #'code-char codes)))
               (loop for left in characters
                     always (loop for right in characters
                                  for table = (make-hash-table :test 'equalp)
                                  do (setf (gethash left table) t)
                                  always (and (eq (char-equal left right) (equalp left right))
                                              (eq (char-equal left right) (gethash right table))))))",
            "T",
        ),
    ]);
}
