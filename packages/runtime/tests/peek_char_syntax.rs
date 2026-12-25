//! Evaluator tests for the whitespace `(peek-char t)` skips.

use ncl_runtime::Runtime;

fn eval(source: &str) -> String {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    runtime.format_result(result)
}

#[test]
fn a_space_with_constituent_syntax_is_not_skipped() {
    assert_eq!(
        eval(
            "(let ((*readtable* (copy-readtable)) (in (make-string-input-stream \"  x\")))
               (set-syntax-from-char (code-char 32) (code-char 97))
               (list (char-code (peek-char t in)) (char-code (read-char in))))"
        ),
        "(32 32)"
    );
}

#[test]
fn a_letter_with_whitespace_syntax_is_skipped() {
    assert_eq!(
        eval(
            "(let ((*readtable* (copy-readtable)) (in (make-string-input-stream \"xxa\")))
               (set-syntax-from-char (code-char 120) (code-char 32))
               (list (char-code (peek-char t in)) (char-code (read-char in))))"
        ),
        "(97 97)"
    );
}

#[test]
fn a_character_outside_the_syntax_table_is_not_skipped() {
    assert_eq!(
        eval(
            "(char-code
               (peek-char t (make-string-input-stream
                              (concatenate 'string \" \" (string (code-char 955))))))"
        ),
        "955"
    );
}

#[test]
fn a_value_that_is_not_a_readtable_is_a_type_error() {
    assert_eq!(
        eval(
            "(let ((in (make-string-input-stream \" a\")))
               (handler-case (let ((*readtable* 5)) (peek-char t in))
                 (type-error (condition)
                   (list (type-error-datum condition)
                         (char-code (read-char in))))))"
        ),
        "(5 32)"
    );
}
