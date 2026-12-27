//! Which top-level forms a source load, `compile-file`, and a FASL load run
//! (CLHS 3.2.3.1).

use ncl_runtime::Runtime;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Source(PathBuf);

impl Source {
    fn new(contents: &str) -> TestResult<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ncl-top-level-{}-{}.lisp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, contents)?;
        Ok(Self(path))
    }

    fn fasl(&self) -> PathBuf {
        self.0.with_extension("fasl")
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        for path in [self.0.clone(), self.fasl()] {
            if path.exists() && std::fs::remove_file(&path).is_err() {
                eprintln!("left {}", path.display());
            }
        }
    }
}

/// A runtime where `(note x)` appends `x` to `*log*`.
fn recorder() -> TestResult<Runtime> {
    let mut runtime = Runtime::new()?;
    runtime.eval(
        "(defparameter *log* nil) \
         (defun note (x) (setq *log* (append *log* (list x))) x)",
    )?;
    Ok(runtime)
}

fn show(runtime: &mut Runtime, form: &str) -> TestResult<String> {
    let value = runtime.eval(form)?;
    Ok(runtime.format_result(value))
}

/// What `contents` notes in a source load, in `compile-file`, and in a FASL
/// load, each in its own runtime.
fn stages(contents: &str) -> TestResult<[String; 3]> {
    let source = Source::new(contents)?;
    let mut loading = recorder()?;
    loading.load_file(&source.0)?;
    let mut compiling = recorder()?;
    assert_eq!(compiling.compile_file(&source.0)?, (source.fasl(), false));
    let mut reloading = recorder()?;
    reloading.load_file(source.fasl())?;
    Ok([
        show(&mut loading, "*log*")?,
        show(&mut compiling, "*log*")?,
        show(&mut reloading, "*log*")?,
    ])
}

fn check_stages(cases: &[(&str, [&str; 3])]) -> TestResult {
    all_hold(cases.iter().map(|(contents, expected)| {
        let observed = stages(contents).map_err(|error| format!("{contents}: {error}"))?;
        if observed == *expected {
            Ok(())
        } else {
            Err(format!("{contents}: {observed:?}, not {expected:?}"))
        }
    }))
}

/// Report every failed case instead of only the first one.
fn all_hold(outcomes: impl Iterator<Item = Result<(), String>>) -> TestResult {
    let failures = outcomes.filter_map(Result::err).collect::<Vec<_>>();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; ").into())
    }
}

fn compile_error(contents: &str) -> TestResult<String> {
    let source = Source::new(contents)?;
    let error = Runtime::new()?
        .compile_file(&source.0)
        .err()
        .ok_or_else(|| format!("{contents} compiled"))?;
    assert!(!source.fasl().exists(), "{contents}");
    Ok(error.to_string())
}

#[test]
fn every_combination_of_situations_runs_in_its_own_stages() -> TestResult {
    check_stages(&[
        ("(eval-when () (note 1))", ["NIL", "NIL", "NIL"]),
        ("(eval-when (:execute) (note 1))", ["(1)", "NIL", "NIL"]),
        (
            "(eval-when (:load-toplevel) (note 1))",
            ["NIL", "NIL", "(1)"],
        ),
        (
            "(eval-when (:load-toplevel :execute) (note 1))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(eval-when (:compile-toplevel) (note 1))",
            ["NIL", "(1)", "NIL"],
        ),
        (
            "(eval-when (:compile-toplevel :execute) (note 1))",
            ["(1)", "(1)", "NIL"],
        ),
        (
            "(eval-when (:compile-toplevel :load-toplevel) (note 1))",
            ["NIL", "(1)", "(1)"],
        ),
        (
            "(eval-when (:compile-toplevel :load-toplevel :execute) (note 1))",
            ["(1)", "(1)", "(1)"],
        ),
    ])
}

#[test]
fn eval_when_below_the_top_level_follows_only_execute() -> TestResult {
    check_stages(&[
        ("(let () (eval-when () (note 1)))", ["NIL", "NIL", "NIL"]),
        (
            "(let () (eval-when (:compile-toplevel :load-toplevel) (note 1)))",
            ["NIL", "NIL", "NIL"],
        ),
        (
            "(let () (eval-when (:execute) (note 1)))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(let () (eval-when (:compile-toplevel :execute) (note 1)))",
            ["(1)", "NIL", "(1)"],
        ),
    ])
}

#[test]
fn nested_eval_when_follows_the_mode_of_the_outer_one() -> TestResult {
    check_stages(&[
        (
            "(eval-when (:compile-toplevel :load-toplevel) (eval-when (:execute) (note 1)))",
            ["NIL", "(1)", "NIL"],
        ),
        (
            "(eval-when (:compile-toplevel :load-toplevel :execute)
               (eval-when (:load-toplevel :execute) (note 1))
               (eval-when (:load-toplevel) (note 2))
               (note 3))",
            ["(1 3)", "(1 3)", "(1 2 3)"],
        ),
        (
            "(eval-when (:compile-toplevel)
               (eval-when (:execute) (note 1))
               (eval-when (:compile-toplevel :load-toplevel) (note 2)))",
            ["NIL", "(1)", "NIL"],
        ),
        (
            "(eval-when (:load-toplevel :execute) (eval-when (:compile-toplevel) (note 1)))",
            ["NIL", "(1)", "NIL"],
        ),
    ])
}

#[test]
fn bodies_of_other_top_level_operators_are_top_level_forms() -> TestResult {
    check_stages(&[
        (
            "(progn (note 1) (eval-when (:compile-toplevel) (note 2)))",
            ["(1)", "(2)", "(1)"],
        ),
        (
            "(locally (declare (optimize speed))
               (note 1)
               (eval-when (:compile-toplevel) (note 2)))",
            ["(1)", "(2)", "(1)"],
        ),
        (
            "(macrolet ((ct (x) `(eval-when (:compile-toplevel) (note ,x)))
                        (both (x) `(progn (ct ,x) (note ,x))))
               (declare (optimize speed))
               (both 1))",
            ["(1)", "(1)", "(1)"],
        ),
        (
            "(symbol-macrolet ((one 1))
               (note one)
               (eval-when (:compile-toplevel) (note one)))",
            ["(1)", "(1)", "(1)"],
        ),
        (
            "(macrolet ((outer () 1))
               (macrolet ((inner () '(outer)))
                 (locally (note (inner)))
                 (eval-when (:compile-toplevel :load-toplevel :execute) (note (+ 1 (inner))))))",
            ["(1 2)", "(2)", "(1 2)"],
        ),
        (
            "(symbol-macrolet ((place (note 1))) place)",
            ["(1)", "NIL", "(1)"],
        ),
    ])
}

#[test]
fn a_global_macro_yields_top_level_forms() -> TestResult {
    check_stages(&[(
        "(defmacro both (x) `(progn (eval-when (:compile-toplevel) (note ,x)) (note (1+ ,x))))
         (both 1)",
        ["(2)", "(1)", "(2)"],
    )])
}

#[test]
fn a_symbol_macro_yields_top_level_forms() -> TestResult {
    let stages = ["(2)", "(1)", "(2)"];
    check_stages(&[
        (
            "(define-symbol-macro both (progn (eval-when (:compile-toplevel) (note 1)) (note 2)))
             both",
            stages,
        ),
        (
            "(symbol-macrolet ((both (progn (eval-when (:compile-toplevel) (note 1)) (note 2))))
               both)",
            stages,
        ),
    ])
}

#[test]
fn operators_without_a_body_do_nothing() -> TestResult {
    check_stages(&[(
        "(progn) (locally) (eval-when (:compile-toplevel :load-toplevel :execute))
         (eval-when (:load-toplevel)) (macrolet ()) (symbol-macrolet ()) nil 42",
        ["NIL", "NIL", "NIL"],
    )])
}

#[test]
fn compile_file_does_not_run_ordinary_forms() -> TestResult {
    let source = Source::new(
        "(defun plain () 1) (defvar *plain* (note 1)) (setq *seen* 1) (note 2) (error \"late\")",
    )?;
    let mut runtime = recorder()?;
    runtime.eval("(defparameter *seen* 0)")?;
    runtime.compile_file(&source.0)?;
    assert_eq!(
        show(
            &mut runtime,
            "(list (fboundp 'plain) (boundp '*plain*) *seen* *log*)"
        )?,
        "(NIL NIL 0 NIL)"
    );
    let error = runtime
        .load_file(source.fasl())
        .err()
        .ok_or("the FASL signals an error")?;
    assert!(error.to_string().contains("late"), "{error}");
    assert_eq!(
        show(&mut runtime, "(list (plain) *plain* *seen* *log*)")?,
        "(1 1 1 (1 2))"
    );
    Ok(())
}

#[test]
fn later_forms_can_use_the_definitions_of_the_same_file() -> TestResult {
    check_stages(&[
        ("(defmacro m () 1) (note (m))", ["(1)", "NIL", "(1)"]),
        (
            "(locally (defmacro m () 1)) (note (m))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(macrolet ((define (name value) `(defmacro ,name () ,value))) (define m 1))
             (note (m))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(define-symbol-macro one 1) (note one)",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(defconstant +n+ 1) (defmacro m () (list 'quote (list +n+)))
             (note (m)) (note #.+n+)",
            ["((1) 1)", "NIL", "((1) 1)"],
        ),
        (
            "(deftype small () '(integer 0 9)) (note (typep 1 'small))",
            ["(T)", "NIL", "(T)"],
        ),
        (
            "(defstruct point x) (note (point-x (make-point :x 1)))
             (note (typep (make-point) 'point))",
            ["(1 T)", "NIL", "(1 T)"],
        ),
        (
            "(define-condition odd (error) ())
             (note (handler-case (error 'odd) (odd () 1)))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(defun store (place value) (setf (car place) value))
             (defsetf first-of store)
             (note (let ((c (list 0))) (setf (first-of c) 1) (car c)))",
            ["(1)", "NIL", "(1)"],
        ),
        (
            "(defpackage \"NCL-TOP-LEVEL\" (:use \"COMMON-LISP\") (:export \"VALUE\"))
             (in-package \"NCL-TOP-LEVEL\")
             (defun value () 1)
             (in-package \"COMMON-LISP-USER\")
             (note (ncl-top-level:value))",
            ["(1)", "NIL", "(1)"],
        ),
    ])
}

#[test]
fn compile_file_proclaims_variables_special_without_initializing_them() -> TestResult {
    check_stages(&[(
        "(defvar *v* (note 1))
         (defparameter *w* (note 2))
         (eval-when (:compile-toplevel)
           (note (let ((*v* 3) (*w* 4))
                   (list (symbol-value '*v*) (symbol-value '*w*)))))",
        ["(1 2)", "((3 4))", "(1 2)"],
    )])
}

#[test]
fn compile_file_reports_malformed_top_level_forms() -> TestResult {
    let cases = [
        ("(eval-when)", "missing situations"),
        ("(eval-when (1) 2)", "must be keywords"),
        ("(eval-when :nowhere 1)", "unknown eval-when situation"),
        ("(macrolet)", "macrolet"),
        ("(symbol-macrolet)", "symbol-macrolet"),
        ("(macrolet ((m)) (m))", "macrolet"),
        ("(symbol-macrolet ((1 2)) 3)", "typeerror"),
        ("(macrolet ((m () (error \"boom\"))) (m))", "boom"),
        ("(macrolet ((m () '(m))) (m))", "expansion limit exceeded"),
        ("(defun broken () (let ((1 2)) 3))", "typeerror"),
        ("(eval-when (:compile-toplevel) (error \"early\"))", "early"),
    ];
    all_hold(cases.into_iter().map(|(contents, expected)| {
        let error = compile_error(contents).map_err(|error| format!("{contents}: {error}"))?;
        if error.to_lowercase().contains(expected) {
            Ok(())
        } else {
            Err(format!("{contents}: {error}"))
        }
    }))
}

#[test]
fn top_level_processing_survives_a_collection_at_every_allocation() -> TestResult {
    let source = Source::new(
        "(macrolet ((ct (x) `(eval-when (:compile-toplevel) (note ,x))))
           (locally (ct 1) (note 2)))",
    )?;
    let mut runtime = recorder()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    runtime.compile_file(&source.0)?;
    runtime.load_file(source.fasl())?;
    runtime.set_gc_stress(false);
    assert_eq!(show(&mut runtime, "*log*")?, "(1 2)");
    Ok(())
}
