//! Integration tests for the Common Lisp READ-FROM-STRING function.

use ncl_runtime::Runtime;

fn eval_printed(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime.eval(source).unwrap_or_else(|error| {
        panic!("READ-FROM-STRING evaluation failed for {source:?}: {error:?}")
    });
    runtime.format_result(value)
}

#[test]
fn destructive_splice_reader_matches_backquote_behavior() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    for source in [
        "(consp (read-from-string \"`(,.f)\"))",
        "(let ((a (list 2 3))) (equal `(1 ,.a 4) (list 1 2 3 4)))",
        "(let ((a (list 2 3))) (equalp `#(1 ,.a 4) #(1 2 3 4)))",
        "(let ((a (list 2 3))) (equal `(1 ,. a 4) (list 1 2 3 4)))",
        "(let ((*read-suppress* t)) (null (read-from-string \"`(,.f)\")))",
        "(consp (read-from-string \"``(,,.a)\"))",
        "(let ((a 2) (b (list 3 4))) (equal `(1 ,a ,@b) (list 1 2 3 4)))",
    ] {
        assert_eq!(eval_printed(&mut runtime, source), "T", "{source}");
    }
}

#[test]
fn read_from_string_returns_the_unread_character_position() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    // CLHS READ-FROM-STRING (23.2.6) defines the second value as a character index.
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"λ 12\" nil nil :start 2))",
        ),
        "(12 4)"
    );
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"(a) x\"))",
        ),
        "((A) 3)"
    );
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"(a) x\" nil nil :preserve-whitespace t))",
        ),
        "((A) 3)"
    );
}

#[test]
fn read_from_string_obeys_start_and_end_character_indices() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"λ 12 trailing\" nil nil :start 2 :end 4))",
        ),
        "(12 4)"
    );
}

#[test]
fn read_from_string_preserves_whitespace_when_requested() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \" 1 3 5\" t nil :start 2))",
        ),
        "(3 5)"
    );
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \" 1 3 5\" t nil :start 2 :preserve-whitespace t))",
        ),
        "(3 4)"
    );
}

#[test]
fn read_from_string_uses_live_read_base_and_exact_keyword_names() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    // CLHS *READ-BASE*: https://www.lispworks.com/documentation/HyperSpec/Body/v_rd_bas.htm
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(let ((*read-base* 16)) (read-from-string \"F\"))"
        ),
        "15"
    );
    // CLHS keyword matching uses STRING=: https://www.lispworks.com/documentation/HyperSpec/Body/03_dad.htm
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(handler-case (read-from-string \"1\" nil nil :|start| 0) (program-error () :seen))",
        ),
        ":SEEN"
    );
}

#[test]
fn read_from_string_keeps_values_live_during_gc() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);

    assert_eq!(
        eval_printed(
            &mut runtime,
            "(let ((value (list 42)) (table (copy-readtable)))\n                 (let ((*readtable* table))\n                   (multiple-value-list (read-from-string \"\" nil value))))",
        ),
        "((42) 0)"
    );

    assert_eq!(
        eval_printed(
            &mut runtime,
            "(let ((index 4611686018427387904)) (handler-case (read-from-string \"12\" nil nil :start index) (type-error (condition) (= (type-error-datum condition) index))))",
        ),
        "T"
    );

    runtime.set_gc_stress(false);
}

#[test]
fn read_from_string_returns_eof_value_or_signals_end_of_file() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"λ \" nil :eof :start 1))",
        ),
        "(:EOF 2)"
    );
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(handler-case (read-from-string \"\") (end-of-file () :seen))",
        ),
        ":SEEN"
    );
}

#[test]
fn read_from_string_obeys_read_eval() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));

    assert_eq!(
        eval_printed(&mut runtime, "(read-from-string \"#.(+ 1 2)\")"),
        "3"
    );
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(handler-case (let ((*read-eval* nil)) (read-from-string \"#.(+ 1 2)\")) (reader-error () :seen))",
        ),
        ":SEEN"
    );
}

#[test]
fn read_from_string_consumes_token_whitespace_after_block_comment() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(multiple-value-list (read-from-string \"#|x|#1 2\"))"
        ),
        "(1 7)"
    );
}

#[test]
fn read_from_string_checks_arguments_and_keyword_options() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    for (source, expected) in [
        (
            "(handler-case (read-from-string 42) (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"1\" nil nil :start) (program-error () :program))",
            ":PROGRAM",
        ),
        (
            "(handler-case (read-from-string \"1\" nil nil :unknown 1) (program-error () :program))",
            ":PROGRAM",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil 42 1) (program-error () :program))",
            ":PROGRAM",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil (quote other) 1) (program-error () :program))",
            ":PROGRAM",
        ),
        (
            "(read-from-string \"12\" nil nil :unknown 1 :allow-other-keys t)",
            "12",
        ),
        (
            "(multiple-value-list (read-from-string \"12\" nil nil :start 0 :start 1 :end nil))",
            "(12 2)",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :start -1) (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :end 3) (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :start \"x\") (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :start 2 :end 1) (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :start 10000000000000000000000000000000000000000) (type-error () :type))",
            ":TYPE",
        ),
        (
            "(handler-case (read-from-string \"12\" nil nil :start -10000000000000000000000000000000000000000) (type-error () :type))",
            ":TYPE",
        ),
    ] {
        assert_eq!(eval_printed(&mut runtime, source), expected, "{source}");
    }
}

#[test]
fn read_from_string_observes_dynamic_reader_options_and_errors() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    for (source, expected) in [
        (
            "(multiple-value-bind (value position) (read-from-string \"\" nil) (and (null value) (= position 0)))",
            "T",
        ),
        ("(multiple-value-list (read-from-string \"1)x\"))", "(1 1)"),
        (
            "(let ((*read-default-float-format* (quote double-float))) (typep (read-from-string \"1.0\") (quote double-float)))",
            "T",
        ),
        (
            "(handler-case (read-from-string \"(\") (end-of-file () :eof))",
            ":EOF",
        ),
        (
            "(let ((*read-suppress* t)) (read-from-string \"123\"))",
            "NIL",
        ),
    ] {
        assert_eq!(eval_printed(&mut runtime, source), expected, "{source}");
    }
}

#[test]
fn read_from_string_rejects_invalid_dynamic_read_base() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert!(matches!(
        runtime.eval("(let ((*read-base* 1)) (read-from-string \"10\"))"),
        Err(ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. }) if report.contains(" is not of type ")
    ));
}

#[test]
fn read_from_string_reports_incomplete_reader_macros() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    for source in [
        "(handler-case (read-from-string \"(a\") (end-of-file () :eof))",
        "(handler-case (read-from-string \"(a\" nil) (end-of-file () :eof))",
        "(handler-case (read-from-string \"'\") (end-of-file () :eof))",
        "(handler-case (read-from-string \"'(\" nil) (end-of-file () :eof))",
        "(handler-case (read-from-string \"\\\"abc\\\\\") (end-of-file () :eof))",
    ] {
        assert_eq!(eval_printed(&mut runtime, source), ":EOF", "{source}");
    }
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(handler-case (read-from-string \"#|c|#)\") (reader-error () :reader))"
        ),
        ":READER"
    );
}

#[test]
fn read_from_string_rejects_invalid_dynamic_reader_options() {
    for (binding, datum, expected) in [
        ("(*package* nil)", "nil", "package"),
        ("(*readtable* nil)", "nil", "readtable"),
        ("(*read-base* nil)", "nil", "(integer 2 36)"),
        ("(*read-base* 1)", "1", "(integer 2 36)"),
        ("(*read-base* 37)", "37", "(integer 2 36)"),
        ("(*read-base* -1)", "-1", "(integer 2 36)"),
        (
            "(*read-default-float-format* nil)",
            "nil",
            "(member short-float single-float double-float long-float)",
        ),
        (
            "(*read-default-float-format* (quote invalid))",
            "invalid",
            "(member short-float single-float double-float long-float)",
        ),
    ] {
        let mut runtime =
            Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
        let source = format!(
            "(handler-case (let ({binding}) (read-from-string \"1.0\")) (type-error (c) (and (equal (type-error-datum c) (quote {datum})) (equal (type-error-expected-type c) (quote {expected})))))"
        );
        assert_eq!(eval_printed(&mut runtime, &source), "T", "{source}");
    }
}

#[test]
fn read_from_string_rejects_empty_package_name() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(handler-case (let ((*package* (make-package \"\"))) (read-from-string \"1\")) (reader-error () :reader))"
        ),
        ":READER"
    );
}

#[test]
fn read_from_string_reports_deleted_packages() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert!(matches!(
        runtime.eval("(let ((p (make-package \"GONE\"))) (delete-package p) (let ((*package* p)) (read-from-string \"1\")))"),
        Err(ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. }) if report.contains(" is not of type ")
    ));
}

#[test]
fn read_from_string_reads_unquote_splicing() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(symbol-name (car (car (car (cdr (read-from-string \"`(,@x)\"))))))"
        ),
        "\"UNQUOTE-SPLICING\""
    );
    for text in [",x", ",@x"] {
        let source =
            format!("(handler-case (read-from-string \"{text}\") (reader-error () :reader))");
        assert_eq!(eval_printed(&mut runtime, &source), ":READER", "{source}");
    }
}

#[test]
fn read_from_string_rejects_bignum_indices() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    for index in ["4611686018427387904", "18446744073709551616"] {
        let source = format!(
            "(handler-case (read-from-string \"12\" nil nil :start {index}) (type-error () :type))"
        );
        assert_eq!(eval_printed(&mut runtime, &source), ":TYPE", "{source}");
    }
}

#[test]
fn read_from_string_uses_long_float_default() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    assert_eq!(
        eval_printed(
            &mut runtime,
            "(let ((*read-default-float-format* (quote long-float))) (typep (read-from-string \"1.0\") (quote double-float)))",
        ),
        "T"
    );
}
