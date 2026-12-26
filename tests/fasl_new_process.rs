//! A FASL that a new process loads (CLHS 3.2.2.2, 3.2.3.1).

#[path = "common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Source(PathBuf);

impl Source {
    fn new(name: &str, contents: &str) -> TestResult<Self> {
        let path = std::env::temp_dir().join(format!(
            "ncl-new-process-{name}-{}.lisp",
            std::process::id()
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

fn run(mode: &str, path: &Path) -> Output {
    common::run_command(Command::new(env!("CARGO_BIN_EXE_ncl")).arg(mode).arg(path))
}

/// Compile `contents` in one process and load the FASL in another. The result
/// is what the load prints.
fn printed_by_the_load(name: &str, contents: &str) -> TestResult<String> {
    let source = Source::new(name, contents)?;
    let compiled = run("--compile-file", &source.0);
    if !compiled.status.success() {
        let error = String::from_utf8_lossy(&compiled.stderr);
        return Err(format!("{name}: compile-file: {error}").into());
    }
    let loaded = run("--load", &source.fasl());
    if !loaded.status.success() {
        let error = String::from_utf8_lossy(&loaded.stderr);
        return Err(format!("{name}: load: {error}").into());
    }
    Ok(String::from_utf8(loaded.stdout)?.trim().to_owned())
}

/// Check that the load of each FASL prints only 42, and report every failure.
fn check(cases: &[(&str, &str)]) -> TestResult {
    let failures = cases
        .iter()
        .filter_map(
            |(name, contents)| match printed_by_the_load(name, contents) {
                Ok(printed) if printed == "42" => None,
                Ok(printed) => Some(format!("{name}: {printed}")),
                Err(error) => Some(error.to_string()),
            },
        )
        .collect::<Vec<_>>();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; ").into())
    }
}

#[test]
fn definitions_made_for_the_compiler_serve_the_load() -> TestResult {
    check(&[
        (
            "helper-macro",
            "(eval-when (:compile-toplevel :execute) (defmacro helper () 41))
             (defun f () (+ 1 (helper)))
             (f)",
        ),
        (
            "expander-function",
            "(eval-when (:compile-toplevel :execute) (defun twice (x) (* 2 x)))
             (defmacro doubled (x) (twice x))
             (defun f () (doubled 21))
             (f)",
        ),
        (
            "read-time-value",
            "(eval-when (:compile-toplevel :execute) (defparameter *answer* 42))
             (defun f () #.*answer*)
             (f)",
        ),
        (
            "compile-only",
            "(eval-when (:compile-toplevel) (defmacro helper () 41))
             (defun f () (+ 1 (helper)))
             (f)",
        ),
        (
            "nested",
            "(eval-when (:compile-toplevel :load-toplevel)
               (eval-when (:execute) (defmacro helper () 41)))
             (defun f () (+ 1 (helper)))
             (f)",
        ),
    ])
}

#[test]
fn read_time_side_effect_does_not_recur_in_a_new_process() -> TestResult {
    check(&[(
        "read-time-side-effect",
        "(defun f () #.(progn (princ \"read-time\") 42)) (f)",
    )])
}

#[test]
fn definitions_that_a_macro_or_progn_yields_serve_the_load() -> TestResult {
    check(&[
        (
            "macro",
            "(defmacro define-helper (name value)
               `(progn (princ \"no\") (defmacro ,name () ,value)))
             (eval-when (:compile-toplevel :execute) (define-helper helper 42))
             (helper)",
        ),
        (
            "local-macro",
            "(eval-when (:compile-toplevel :execute)
               (macrolet ((define (name value) `(locally (defmacro ,name () ,value))))
                 (define helper 42)))
             (helper)",
        ),
        (
            "modify-macro",
            "(eval-when (:compile-toplevel :execute) (define-modify-macro addf (n) +))
             (let ((x 40)) (addf x 2) x)",
        ),
    ])
}

#[test]
fn every_kind_of_definition_serves_the_load() -> TestResult {
    check(&[
        (
            "constant",
            "(eval-when (:compile-toplevel :execute) (defconstant +n+ 42)) #.+n+",
        ),
        (
            "variable",
            "(eval-when (:compile-toplevel :execute) (defvar *n* 42)) #.*n*",
        ),
        (
            "declaim",
            "(eval-when (:compile-toplevel :execute) (declaim (special *s*)))
             (defun read-s () *s*)
             (let ((*s* 42)) (read-s))",
        ),
        (
            "generic-function",
            "(eval-when (:compile-toplevel :execute)
               (defclass answer () ((value :initform 42 :reader value)))
               (defgeneric answer-of (x))
               (defmethod answer-of ((x answer)) (value x)))
             (defmacro m () (answer-of (make-instance 'answer)))
             (m)",
        ),
        (
            "type",
            "(eval-when (:compile-toplevel :execute) (deftype answer () '(eql 42)))
             (if (typep 42 'answer) 42 0)",
        ),
        (
            "package",
            "(defpackage \"NCL-NEW-PROCESS\" (:use \"COMMON-LISP\"))
             (eval-when (:compile-toplevel :execute) (in-package \"NCL-NEW-PROCESS\"))
             (defun f () 42)
             (ncl-new-process::f)",
        ),
    ])
}

#[test]
fn a_constant_serves_the_later_macros_of_its_file() -> TestResult {
    check(&[(
        "constant-in-expander",
        "(defconstant +n+ 42) (defmacro m () (list 'quote (list +n+))) (defun g () (m)) (car (g))",
    )])
}

#[test]
fn other_forms_for_the_compiler_do_not_run_in_the_load() -> TestResult {
    check(&[(
        "ordinary-forms",
        "(eval-when (:compile-toplevel :execute)
           (princ \"no\")
           (let () (defun not-top-level () 1))
           (when t (princ \"no\")))
         (eval-when (:execute) (defun never () 1))
         (if (or (fboundp 'not-top-level) (fboundp 'never)) 0 42)",
    )])
}
