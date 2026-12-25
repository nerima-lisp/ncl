//! A macro call at top level is processed as the forms it expands into
//! (CLHS 3.2.3.1).

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check(name: &str, contents: &str, observe: &str, expected: &str) -> TestResult {
    let source =
        std::env::temp_dir().join(format!("ncl-top-level-{name}-{}.lisp", std::process::id()));
    std::fs::write(&source, contents)?;
    let mut runtime = Runtime::new()?;
    let loaded = runtime.load_file(&source);
    std::fs::remove_file(&source)?;
    loaded?;
    let value = runtime.eval(observe)?;
    assert_eq!(runtime.format_result(value), expected, "{contents}");
    Ok(())
}

#[test]
fn a_macro_defined_in_an_expanded_progn_is_used_by_the_next_form() -> TestResult {
    check(
        "progn",
        "(defmacro u () (quote (progn (defmacro m (x) `(list ,x)) (defun f () (m 1))))) (u)",
        "(f)",
        "(1)",
    )
}

#[test]
fn a_macro_defined_in_an_expanded_eval_when_is_used_by_the_next_form() -> TestResult {
    check(
        "eval-when",
        "(defmacro wrap (&body body) \
           `(eval-when (:compile-toplevel :load-toplevel :execute) ,@body)) \
         (defmacro outer (&body body) `(wrap ,@body)) \
         (outer (defmacro m (((a b)) c) `(list (quote ,a) (quote ,b) ,c)) \
                (defun f () (m ((x y)) 1)))",
        "(f)",
        "(X Y 1)",
    )
}

#[test]
fn an_expanded_eval_when_for_compile_time_only_is_not_run_by_load() -> TestResult {
    check(
        "inactive",
        "(defvar *ran* nil) \
         (defmacro at-compile-time (form) `(eval-when (:compile-toplevel) ,form)) \
         (at-compile-time (setq *ran* t))",
        "*ran*",
        "NIL",
    )
}

#[test]
fn the_forms_of_one_expansion_share_its_uninterned_symbols() -> TestResult {
    check(
        "gensym",
        "(defmacro pair () \
           (let ((g (gensym))) \
             `(progn (defvar *first* (quote ,g)) (defvar *second* (quote ,g))))) \
         (pair)",
        "(eq *first* *second*)",
        "T",
    )
}

#[test]
fn a_gensym_that_names_a_variable_stays_one_symbol_across_the_forms() -> TestResult {
    check(
        "variable",
        "(defvar *seen* nil) \
         (defmacro define-and-read () \
           (let ((g (gensym))) `(progn (defvar ,g 1) (setq *seen* ,g)))) \
         (define-and-read)",
        "*seen*",
        "1",
    )
}

#[test]
fn the_forms_of_a_written_progn_share_the_symbol_the_reader_made() -> TestResult {
    check(
        "written",
        "(progn (defvar *first* (quote #1=#:g)) (defvar *second* (quote #1#)))",
        "(eq *first* *second*)",
        "T",
    )
}

#[test]
fn the_forms_of_one_expansion_share_its_literal_objects() -> TestResult {
    for (name, object) in [
        ("string", "(copy-seq \"a\")"),
        ("pathname", "(parse-namestring \"a.lisp\")"),
        ("bit-vector", "(make-array 2 :element-type (quote bit))"),
        ("array", "(make-array (quote (2 2)) :initial-element 0)"),
    ] {
        check(
            name,
            &format!(
                "(defmacro two () \
                   (let ((object {object})) \
                     `(progn (defvar *first* (quote ,object)) \
                             (defvar *second* (quote ,object))))) \
                 (two)"
            ),
            "(eq *first* *second*)",
            "T",
        )?;
    }
    Ok(())
}

#[test]
fn the_forms_of_a_written_progn_share_the_string_the_reader_made() -> TestResult {
    check(
        "written-string",
        "(progn (defvar *first* #1=\"abc\") (defvar *second* #1#))",
        "(eq *first* *second*)",
        "T",
    )
}

fn load_error(name: &str, contents: &str) -> Result<String, Box<dyn std::error::Error>> {
    let source =
        std::env::temp_dir().join(format!("ncl-top-level-{name}-{}.lisp", std::process::id()));
    std::fs::write(&source, contents)?;
    let mut runtime = Runtime::new()?;
    let loaded = runtime.load_file(&source);
    std::fs::remove_file(&source)?;
    match loaded {
        Ok(value) => Err(format!("{contents} loaded {}", runtime.format_result(value)).into()),
        Err(error) => Ok(error.to_string()),
    }
}

#[test]
fn a_top_level_macro_that_never_stops_expanding_is_an_error() -> TestResult {
    let error = load_error("forever", "(defmacro forever () '(forever)) (forever)")?;
    assert!(error.contains("expansion limit exceeded"), "{error}");
    Ok(())
}

#[test]
fn a_top_level_form_that_cannot_be_expanded_is_an_error() -> TestResult {
    for (name, contents) in [
        ("boom", "(defmacro boom () (error \"boom\")) (boom)"),
        ("dotted", "(car . 1)"),
        ("number-operator", "(1 2)"),
    ] {
        load_error(name, contents)?;
    }
    Ok(())
}

#[test]
fn a_top_level_lambda_form_is_evaluated() -> TestResult {
    check(
        "lambda",
        "(defvar *ran* nil) ((lambda () (setq *ran* t)))",
        "*ran*",
        "T",
    )
}
