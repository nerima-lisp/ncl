//! End-to-end tests for package prefixes, name escaping, and bit vector syntax.

#[path = "common/mod.rs"]
mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

#[test]
fn symbols_print_relative_to_the_current_package() {
    let cases = [
        ("'foo", "FOO"),
        (
            r#"(format nil "~S ~S ~A" 'foo :bar :bar)"#,
            r#""FOO :BAR BAR""#,
        ),
        (
            r#"(let ((*package* (find-package "KEYWORD")))
                 (list (prin1-to-string 'foo) (prin1-to-string 'car) (princ-to-string 'foo)))"#,
            r#"("COMMON-LISP-USER::FOO" "COMMON-LISP:CAR" "FOO")"#,
        ),
        (
            r#"(let* ((package (make-package "E2E-PRINT-HOME" :use nil))
                      (outside (intern "OUTSIDE" package))
                      (inside (intern "INSIDE" package)))
                 (export outside package)
                 (append (list (prin1-to-string outside) (prin1-to-string inside))
                         (let ((*package* package))
                           (list (prin1-to-string outside) (prin1-to-string inside)))))"#,
            r#"("E2E-PRINT-HOME:OUTSIDE" "E2E-PRINT-HOME::INSIDE" "OUTSIDE" "INSIDE")"#,
        ),
        (
            r#"(string-equal (write-to-string 'abc :case :upcase) "abc")"#,
            "T",
        ),
        (
            r#"(string-equal (write-to-string 'abc :case :downcase) "abc")"#,
            "T",
        ),
        (
            r#"(string-equal (write-to-string 'abc :case :capitalize) "abc")"#,
            "T",
        ),
        (
            r#"(string= (write-to-string 'abc :case :upcase) "ABC")"#,
            "T",
        ),
        (
            r#"(string= (write-to-string 'abc :case :downcase) "abc")"#,
            "T",
        ),
        (
            r#"(string= (write-to-string 'abc :case :capitalize) "Abc")"#,
            "T",
        ),
    ];
    assert_ncl_eval_cases(
        &cases.map(|(source, expected)| CliEvalCase::new(source, source, expected)),
    );
}

#[test]
fn escaped_symbol_names_read_back_as_the_same_symbol() {
    let cases = [
        (
            r"(mapcar (lambda (name) (eq name (read-from-string (prin1-to-string name))))
                      '(|1/2| |1E5| |-1/2| |..| |A:B| |:X| |lower| 1+))",
            "(T T T T T T T T)",
        ),
        ("'(|1/2| |A:B| 1+)", "(|1/2| |A:B| 1+)"),
        (
            r"(let ((*print-base* 16) (*read-base* 16))
                (eq '|FACE| (read-from-string (prin1-to-string '|FACE|))))",
            "T",
        ),
        (
            r"(let ((*print-case* :downcase))
                (mapcar (lambda (name) (eq name (read-from-string (prin1-to-string name))))
                        '(foo |lower| |Mixed|)))",
            "(T T T)",
        ),
        (
            r"(let ((*print-case* :downcase))
                (list (prin1-to-string 'foo) (prin1-to-string '|lower|)))",
            r#"("foo" "|lower|")"#,
        ),
    ];
    assert_ncl_eval_cases(
        &cases.map(|(source, expected)| CliEvalCase::new(source, source, expected)),
    );
}

#[test]
fn bit_vectors_print_as_bit_vector_syntax() {
    let cases = [
        ("#*", "#*"),
        ("#*001101010011011", "#*001101010011011"),
        (
            "(make-array 5 :displaced-to #*0011010 :displaced-index-offset 1 :element-type 'bit)",
            "#*01101",
        ),
        (
            "(make-array 10 :element-type 'bit :initial-contents '(1 0 0 1 0 0 1 1 1 0) :fill-pointer 5)",
            "#*10010",
        ),
        (
            "(make-array 10 :element-type 'bit :initial-contents '(1 0 0 1 0 0 1 1 1 0) :adjustable t)",
            "#*1001001110",
        ),
        (
            "(write-to-string #*1101 :level 0 :length 0)",
            r##""#*1101""##,
        ),
    ];
    assert_ncl_eval_cases(
        &cases.map(|(source, expected)| CliEvalCase::new(source, source, expected)),
    );
}
