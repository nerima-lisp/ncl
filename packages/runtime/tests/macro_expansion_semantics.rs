//! Observable behavior of the `WITH-OUTPUT-TO-STRING`, package, modify-macro
//! and variable definition expansions.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_session(cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    for (form, expected) in cases {
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

const MAKE_DESTINATION: &str = "(progn (defun destination () \
   (make-array 1 :element-type 'character :initial-element #\\a \
                 :fill-pointer 1 :adjustable t)) \
   (defun text (string) (concatenate 'string string)) t)";

#[test]
fn with_output_to_string_appends_to_a_given_string_and_returns_the_body_values() -> TestResult {
    assert_session(&[
        (MAKE_DESTINATION, "T"),
        (
            "(let* ((out (destination)) \
                    (values (multiple-value-list \
                              (with-output-to-string (s out) (write-string \"bcd\" s) (values 1 2))))) \
               (list values (text out)))",
            "((1 2) \"abcd\")",
        ),
        (
            "(let ((out (destination))) \
               (list (multiple-value-list (with-output-to-string (s out) (values))) (text out)))",
            "(NIL \"a\")",
        ),
        (
            "(let ((out (destination))) \
               (list (block nil (with-output-to-string (s out) (write-char #\\b s) (return :left))) \
                     (text out)))",
            "(:LEFT \"ab\")",
        ),
        (
            "(let ((i 0) (out (destination)) string type) \
               (with-output-to-string (s (progn (setq string (incf i)) out) \
                                         :element-type (progn (setq type (incf i)) 'character)) \
                 (declare (ignorable s))) \
               (list i string type))",
            "(2 1 2)",
        ),
    ])
}

#[test]
fn with_output_to_string_returns_the_text_without_a_string() -> TestResult {
    assert_session(&[
        (
            "(with-output-to-string (s nil) (write-string \"abc\" s) 1)",
            "\"abc\"",
        ),
        (
            "(with-output-to-string (s nil :element-type 'base-char) (write-char #\\b s))",
            "\"b\"",
        ),
        (
            "(let* (seen (text (with-output-to-string (s :element-type (progn (setq seen t) 'character)) \
                                (write-char #\\c s)))) \
               (list seen text))",
            "(T \"c\")",
        ),
    ])
}

#[test]
fn with_output_to_string_validates_its_options() -> TestResult {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(with-output-to-string (s nil :unknown 1 :allow-other-keys t) (write-char #\\d s))",
    )?;
    assert_eq!(runtime.format_result(value), "\"d\"");
    for (specification, condition) in [
        ("(s nil :unknown 1)", "program-error"),
        ("(s nil element-type 'character)", "program-error"),
        ("(s nil :element-type)", "error"),
        ("(1)", "error"),
        ("()", "error"),
    ] {
        let value = runtime.eval(&format!(
            "(handler-case (macroexpand-1 '(with-output-to-string {specification} 1)) \
               ({condition} () :caught))"
        ))?;
        assert_eq!(runtime.format_result(value), ":CAUGHT", "{specification}");
    }
    Ok(())
}

#[test]
fn in_package_signals_a_package_error_naming_the_missing_package() -> TestResult {
    assert_session(&[(
        "(handler-case (eval '(in-package \"NCL-GAPS-MISSING\")) \
           (package-error (c) (package-error-package c)))",
        "\"NCL-GAPS-MISSING\"",
    )])
}

#[test]
fn defpackage_imports_of_missing_symbols_are_correctable_package_errors() -> TestResult {
    assert_session(&[
        (
            "(progn (defpackage \"NCL-GAPS-SOURCE\" (:use) (:export \"PRESENT\")) t)",
            "T",
        ),
        (
            "(handler-case (eval '(defpackage \"NCL-GAPS-A\" (:use) \
                                   (:import-from \"NCL-GAPS-SOURCE\" \"ABSENT\"))) \
               (package-error (c) (package-error-package c)))",
            "\"NCL-GAPS-SOURCE\"",
        ),
        (
            "(handler-case (eval '(defpackage \"NCL-GAPS-B\" (:use) \
                                   (:shadowing-import-from \"NCL-GAPS-SOURCE\" \"ABSENT\"))) \
               (package-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-bind ((package-error #'continue)) \
               (eval '(defpackage \"NCL-GAPS-C\" (:use) \
                        (:import-from \"NCL-GAPS-SOURCE\" \"PRESENT\" \"ABSENT\"))) \
               (list (eq (find-symbol \"ABSENT\" \"NCL-GAPS-C\") \
                         (find-symbol \"ABSENT\" \"NCL-GAPS-SOURCE\")) \
                     (eq (find-symbol \"PRESENT\" \"NCL-GAPS-C\") \
                         (find-symbol \"PRESENT\" \"NCL-GAPS-SOURCE\")) \
                     (package-name (symbol-package (find-symbol \"ABSENT\" \"NCL-GAPS-C\")))))",
            "(T T \"NCL-GAPS-SOURCE\")",
        ),
        (
            "(progn (defpackage \"NCL-GAPS-D\" (:use) (:import-from \"COMMON-LISP\" \"NIL\")) \
               (multiple-value-list (find-symbol \"NIL\" \"NCL-GAPS-D\")))",
            "(NIL :INTERNAL)",
        ),
    ])
}

#[test]
fn defpackage_corrects_the_missing_names_among_a_thousand_imports() -> TestResult {
    let names = (0..1000)
        .map(|index| format!("\"N{index}\""))
        .collect::<Vec<_>>();
    let present = names
        .iter()
        .enumerate()
        .filter(|(index, _)| index % 500 != 499)
        .map(|(_, name)| name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let names = names.join(" ");
    let mut runtime = Runtime::new()?;
    for (option, target) in [
        (":import-from", "NCL-GAPS-MANY-A"),
        (":shadowing-import-from", "NCL-GAPS-MANY-B"),
    ] {
        let source = format!("{target}-SOURCE");
        let value = runtime.eval(&format!(
            "(let ((signaled 0) (imported 0)) \
               (eval '(defpackage \"{source}\" (:use) (:export {present}))) \
               (handler-bind ((package-error (lambda (c) (incf signaled) (continue c)))) \
                 (eval '(defpackage \"{target}\" (:use) ({option} \"{source}\" {names})))) \
               (do-symbols (s \"{target}\") \
                 (when (eq (symbol-package s) (find-package \"{source}\")) (incf imported))) \
               (list signaled imported))"
        ))?;
        assert_eq!(runtime.format_result(value), "(2 1000)", "{option}");
    }
    Ok(())
}

#[test]
fn modify_macros_expand_symbol_macro_places_once() -> TestResult {
    assert_session(&[
        (
            "(define-modify-macro gaps-incf (&optional (delta 1)) + \"Add.\")",
            "GAPS-INCF",
        ),
        (
            "(let ((i 0) (v (vector 1 2 3))) \
               (symbol-macrolet ((place (svref v (incf i)))) \
                 (list (gaps-incf place 10) i v)))",
            "(12 1 #(1 12 3))",
        ),
        ("(let ((x 1)) (gaps-incf x) x)", "2"),
        (
            "(define-modify-macro gaps-append (first &rest others) append)",
            "GAPS-APPEND",
        ),
        (
            "(let ((x (list 1))) (gaps-append x '(2) '(3) '(4)) x)",
            "(1 2 3 4)",
        ),
    ])
}

#[test]
fn variable_definitions_check_their_argument_count_before_any_effect() -> TestResult {
    let mut runtime = Runtime::new()?;
    for form in [
        "(defvar)",
        "(defvar *gaps* 1 \"doc\" 2)",
        "(defparameter *gaps*)",
        "(defparameter *gaps* 1 \"doc\" 2)",
        "(defconstant *gaps*)",
        "(defconstant *gaps* 1 \"doc\" 2)",
    ] {
        let source = format!("(handler-case (eval '{form}) (program-error () :caught))");
        let value = runtime.eval(&source)?;
        assert_eq!(runtime.format_result(value), ":CAUGHT", "{form}");
    }
    let value = runtime
        .eval("(list (constantp '*gaps*) (funcall (let ((*gaps* 1)) (lambda () *gaps*))))")?;
    assert_eq!(runtime.format_result(value), "(NIL 1)");
    let value = runtime.eval("(progn (defparameter *gaps* 1 \"doc\") *gaps*)")?;
    assert_eq!(runtime.format_result(value), "1");
    Ok(())
}
