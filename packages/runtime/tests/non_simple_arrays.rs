//! Non-simple arrays seen through `STRINGP`, `ADJUST-ARRAY` and `VECTOR-PUSH-EXTEND`.

use ncl_runtime::Runtime;

fn assert_forms(forms: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut failures = Vec::new();
    for &(source, expected) in forms {
        let actual = match runtime.eval(source) {
            Ok(value) => runtime.format_result(value),
            Err(error) => error.to_string(),
        };
        if actual != expected {
            failures.push(format!("{source}: got {actual}, want {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn non_simple_character_vectors_are_strings() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(stringp (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))",
            "T",
        ),
        (
            "(stringp (make-array 3 :element-type 'character :adjustable t))",
            "T",
        ),
        (
            "(let ((s (make-array 2 :element-type 'character :displaced-to \"abc\" \
              :displaced-index-offset 1))) (list (stringp s) (string= s \"bc\") (char s 1)))",
            "(T T #\\c)",
        ),
        (
            "(let ((s (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))) \
              (list (string= s \"ab\") (char s 2) (eq (string s) s) (simple-string-p s)))",
            "(T #\\c T NIL)",
        ),
        (
            "(let ((s (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))) (nstring-upcase s) (setf (char s 2) #\\z) \
              (list (string= s \"AB\") (char s 2)))",
            "(T #\\z)",
        ),
    ])
}

#[test]
fn adjust_array_follows_clhs() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(adjust-array (make-array '(4) :initial-element 0) '(6) :initial-element 17)",
            "#(0 0 0 0 17 17)",
        ),
        (
            "(let ((a (make-array 3 :adjustable t))) (eq a (adjust-array a 5)))",
            "T",
        ),
        (
            "(let ((a (make-array '(2 2) :adjustable t :initial-contents '((1 2) (3 4))))) \
              (adjust-array a '(3 3) :initial-element 0) \
              (list (aref a 0 1) (aref a 1 0) (aref a 1 1) (aref a 2 2)))",
            "(2 3 4 0)",
        ),
        (
            "(handler-case (make-array 3 :displaced-index-offset 1) (type-error () :error))",
            ":ERROR",
        ),
        (
            "(handler-case (adjust-array (make-array 3) 3 :displaced-index-offset 1) \
              (type-error () :error))",
            ":ERROR",
        ),
        (
            "(handler-case (adjust-array (make-array 2) 2 :initial-element 0 \
              :initial-contents '(1 2)) (type-error () :error))",
            ":ERROR",
        ),
        (
            "(adjust-array (make-array 1 :initial-element 0) 2 :initial-element 1 \
              :initial-element 2 :allow-other-keys t :unknown 3)",
            "#(0 1)",
        ),
        (
            "(adjust-array (make-array 1 :initial-element 0) 1 :allow-other-keys nil)",
            "#(0)",
        ),
        (
            "(adjust-array (make-array 2) 2 :initial-contents '(1 2))",
            "#(1 2)",
        ),
        (
            "(let ((v (adjust-array (make-array 2 :element-type 'bit) 3))) \
              (list (typep v 'bit-vector) (length v) (aref v 2)))",
            "(T 3 0)",
        ),
        (
            "(let ((s (adjust-array \"ab\" 3 :initial-element #\\c))) (string= s \"abc\"))",
            "T",
        ),
        (
            "(let* ((a (make-array 4 :initial-element nil)) \
                    (v (make-array 2 :displaced-to a :displaced-index-offset 2 \
                                     :adjustable t :fill-pointer 2))) \
              (vector-push-extend 'foo v 7) (fill-pointer v))",
            "3",
        ),
        (
            "(let ((v (make-array 1 :adjustable t :fill-pointer 0))) \
              (dotimes (i 5) (vector-push-extend i v)) \
              (list (fill-pointer v) (aref v 4)))",
            "(5 4)",
        ),
    ])
}

#[test]
fn coerce_converts_the_missing_types() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(coerce #* 'list)", "NIL"),
        ("(coerce #*10 'list)", "(1 0)"),
        (
            "(let ((v (coerce '(1 0) 'bit-vector))) \
              (list (typep v 'bit-vector) (aref v 0) (aref v 1)))",
            "(T 1 0)",
        ),
        ("(coerce '(1 2) '(vector (unsigned-byte 8)))", "#(1 2)"),
        (
            "(handler-case (coerce '(-1) '(vector (unsigned-byte 8))) (type-error () :bad))",
            ":BAD",
        ),
        (
            "(handler-case (coerce 1.5 '(complex rational)) (type-error () :bad))",
            ":BAD",
        ),
        ("(coerce '|A| 'character)", "#\\A"),
        ("(coerce 0 'complex)", "0"),
        ("(coerce 5/3 'complex)", "5/3"),
        ("(complexp (coerce 1.0 'complex))", "T"),
        ("(coerce 1 (class-of 1))", "1"),
        ("(coerce '(1 0) (find-class 'vector))", "#(1 0)"),
        ("(funcall (coerce '(lambda () 10) 'function))", "10"),
        ("(let ((x *readtable*)) (eq (coerce x (type-of x)) x))", "T"),
        (
            "(handler-case (coerce #(1 2 3) '(vector * 4)) (type-error () :mismatch))",
            ":MISMATCH",
        ),
    ])
}
