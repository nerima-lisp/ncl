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
fn array_and_hash_literals_survive_compile_and_load() -> TestResult {
    check(&[
        ("bit-vector", "(if (equalp '#*101 #*101) 42 0)"),
        (
            "multidimensional-array",
            "(if (= (aref '#2A((1 2) (3 42)) 1 1) 42) 42 0)",
        ),
        (
            "specialized-vector",
            "(if (= (aref '#.(make-array 1 :element-type '(unsigned-byte 8) :initial-element 42) 0) 42) 42 0)",
        ),
        (
            "fill-pointer",
            "(if (= (fill-pointer '#.(make-array 8 :fill-pointer 3)) 3) 42 0)",
        ),
        (
            "adjustable-array",
            "(if (adjustable-array-p '#.(make-array 3 :adjustable t)) 42 0)",
        ),
        (
            "hash-table",
            "(let ((table '#.(let ((table (make-hash-table :test 'equal :rehash-size 2))) (setf (gethash :key table) 42) table))) (if (and (= (gethash :key table) 42) (= (hash-table-rehash-size table) 2)) 42 0))",
        ),
    ])
}

#[test]
fn array_and_hash_literal_cycles_preserve_identity() -> TestResult {
    check(&[
        (
            "displaced-array-cycle",
            "(let ((pair '#.(let* ((base (make-array 1)) (view (make-array 1 :displaced-to base))) (setf (aref base 0) view) (list view base)))) (if (and (eq (array-displacement (first pair)) (second pair)) (eq (aref (second pair) 0) (first pair))) 42 0))",
        ),
        (
            "hash-key-cycle",
            "(let ((pair '#.(let* ((key (cons nil nil)) (table (make-hash-table :test 'equal))) (setf (car key) table (gethash key table) 42) (list key table)))) (if (= (gethash (first pair) (second pair) 0) 42) 42 0))",
        ),
    ])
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
    let source = Source::new(
        "read-time-side-effect",
        "(defun f () #.(progn (princ \"@@read@@\") 42)) (f)",
    )?;
    let compiled = run("--compile-file", &source.0);
    if !compiled.status.success() {
        return Err(format!(
            "compile-file: {}",
            String::from_utf8_lossy(&compiled.stderr)
        )
        .into());
    }
    if String::from_utf8(compiled.stdout)?
        .matches("@@read@@")
        .count()
        != 1
    {
        return Err("read-time form did not run exactly once during compilation".into());
    }
    let loaded = run("--load", &source.fasl());
    if !loaded.status.success() {
        return Err(format!("load: {}", String::from_utf8_lossy(&loaded.stderr)).into());
    }
    if String::from_utf8(loaded.stdout)?.trim() != "42" {
        return Err("FASL load repeated read-time evaluation".into());
    }
    Ok(())
}

#[test]
fn fasl_load_does_not_depend_on_read_eval() -> TestResult {
    let source = Source::new(
        "read-eval",
        "(defun f () #.(progn (princ \"read-time\") 42))",
    )?;
    let compiled = run("--compile-file", &source.0);
    if !compiled.status.success() {
        return Err(format!(
            "compile-file: {}",
            String::from_utf8_lossy(&compiled.stderr)
        )
        .into());
    }
    let pathname = source
        .fasl()
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let wrapper = Source::new(
        "read-eval-wrapper",
        &format!("(let ((*read-eval* nil)) (load \"{pathname}\") (f))"),
    )?;
    let loaded = run("--load", &wrapper.0);
    if !loaded.status.success() {
        return Err(format!("load: {}", String::from_utf8_lossy(&loaded.stderr)).into());
    }
    if String::from_utf8(loaded.stdout)?.trim() != "42" {
        return Err("FASL load repeated read-time evaluation".into());
    }
    Ok(())
}

#[test]
fn fasl_preserves_circular_and_shared_cons_cells() -> TestResult {
    check(&[(
        "cons-identity",
        "(let ((c '#1=(42 . #1#)) (v '#(#2=(42) #2#)))
           (if (and (eq (cdr c) c) (eq (aref v 0) (aref v 1))) 42 0))",
    )])
}

#[test]
fn fasl_graph_gc_stress_strict_forwarding() -> TestResult {
    let source = Source::new(
        "graph-gc",
        "(let ((x '#1=(42 . #1#))) (if (eq (cdr x) x) 42 0))",
    )?;
    let mut runtime = ncl_runtime::Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let (fasl, _) = runtime.compile_file(&source.0)?;
    let value = runtime.load_file(fasl)?;
    if runtime.format_result(value) != "42" {
        return Err("FASL graph lost a circular reference during collection".into());
    }
    Ok(())
}

#[test]
fn empty_fasl_is_rejected() -> TestResult {
    let source = Source::new("empty-fasl", "")?;
    std::fs::write(source.fasl(), [])?;
    let loaded = run("--load", &source.fasl());
    if loaded.status.success() {
        return Err("empty FASL was accepted".into());
    }
    Ok(())
}

#[test]
fn unsupported_literal_is_rejected_during_compilation() -> TestResult {
    let source = Source::new(
        "unsupported-literal",
        "(defparameter *function* #.(function car))",
    )?;
    let compiled = run("--compile-file", &source.0);
    if compiled.status.success() {
        return Err("unsupported literal was accepted".into());
    }
    Ok(())
}

#[test]
fn each_fasl_load_reconstructs_a_fresh_instance() -> TestResult {
    let source = Source::new(
        "fresh-instance",
        "(eval-when (:compile-toplevel :load-toplevel :execute)
           (defclass fresh-item () ())
           (defmethod make-load-form ((object fresh-item) &optional environment)
             (declare (ignore object environment))
             '(make-instance 'fresh-item)))
         (defparameter *loaded-item* #.(make-instance 'fresh-item))",
    )?;
    let compiled = run("--compile-file", &source.0);
    if !compiled.status.success() {
        return Err(format!(
            "compile-file: {}",
            String::from_utf8_lossy(&compiled.stderr)
        )
        .into());
    }
    let pathname = source
        .fasl()
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let wrapper = Source::new(
        "fresh-instance-wrapper",
        &format!(
            "(progn (load \"{pathname}\")
                    (let ((first *loaded-item*))
                      (load \"{pathname}\")
                      (if (and (typep first 'fresh-item)
                               (typep *loaded-item* 'fresh-item)
                               (not (eq first *loaded-item*))) 42 0)))"
        ),
    )?;
    let loaded = run("--load", &wrapper.0);
    if !loaded.status.success() {
        return Err(format!("load: {}", String::from_utf8_lossy(&loaded.stderr)).into());
    }
    if String::from_utf8(loaded.stdout)?.trim() != "42" {
        return Err("FASL loads shared an instance".into());
    }
    Ok(())
}

#[test]
fn shared_instance_remains_identical_in_a_new_process() -> TestResult {
    let source = Source::new(
        "shared-instance",
        "(eval-when (:compile-toplevel :load-toplevel :execute)
           (defvar *saved-count* 0)
           (defclass saved-object () ())
           (defmethod make-load-form ((object saved-object) &optional environment)
             (declare (ignore object environment))
             (incf *saved-count*)
             (princ \"made\")
             '(make-instance 'saved-object)))
         (eval-when (:compile-toplevel)
           (defparameter *saved-object* (make-instance 'saved-object)))
         (defparameter *first-object*
           #.(if (typep *saved-object* 'saved-object) *saved-object*
                 (error \"read-time saved object is not an instance\")))
         (defparameter *second-object* #.*saved-object*)
         #.(progn (format t \"@@count=~A@@\" *saved-count*) nil)
         (if (eq *first-object* *second-object*) 42 0)",
    )?;
    let compiled = run("--compile-file", &source.0);
    if !compiled.status.success() {
        return Err(format!(
            "compile-file: {}",
            String::from_utf8_lossy(&compiled.stderr)
        )
        .into());
    }
    let output = String::from_utf8(compiled.stdout)?;
    let count = output.matches("made").count();
    if count != 1 {
        return Err(format!("MAKE-LOAD-FORM ran {count} times; compile output: {output:?}").into());
    }
    let loaded = run("--load", &source.fasl());
    if !loaded.status.success() {
        return Err(format!("load: {}", String::from_utf8_lossy(&loaded.stderr)).into());
    }
    if String::from_utf8(loaded.stdout)?.trim() != "42" {
        return Err("shared instance was not restored once".into());
    }
    Ok(())
}

#[test]
fn compile_pathnames_survive_in_a_new_process() -> TestResult {
    check(&[(
        "compile-pathnames",
        "(if (and (equal (namestring #.*compile-file-pathname*)
                         #.(namestring *compile-file-pathname*))
                  (equal (namestring #.*compile-file-truename*)
                         #.(namestring *compile-file-truename*)))
             42 0)",
    )])
}

#[test]
fn load_form_dependencies_are_created_and_initialized_in_order() -> TestResult {
    let setup = "
      (eval-when (:compile-toplevel :load-toplevel :execute)
        (defvar *events* nil)
        (defclass saved-item ()
          ((name :initarg :name) (make :initarg :make :initform nil)
           (init :initform nil)))
        (defmethod make-load-form ((item saved-item) &optional environment)
          (declare (ignore environment))
          (let ((name (slot-value item 'name))
                (make (slot-value item 'make))
                (init (slot-value item 'init)))
            (values `(progn (push (list :create ',name) *events*)
                            (make-instance 'saved-item :name ',name :make ',make))
                    `(progn (push (list :init ',name) *events*)
                            (setf (slot-value ',item 'init) ',init))))))
      (eval-when (:compile-toplevel)
        (defparameter *aa* (make-instance 'saved-item :name 'a))
        (defparameter *bb* (make-instance 'saved-item :name 'b))
        (defparameter *cc* (make-instance 'saved-item :name 'c))
        SETUP)
      FORMS
      (if (and CHECKS (equal (reverse *events*) 'EVENTS)) 42 0)";
    let cases = [
        (
            "order-4",
            "(setf (slot-value *bb* 'init) *aa*)",
            "(defparameter *b* #.*bb*) (defparameter *a* #.*aa*)",
            "(eq (slot-value *b* 'init) *a*)",
            "((:create b) (:create a) (:init a) (:init b))",
        ),
        (
            "order-7",
            "(setf (slot-value *bb* 'make) *aa* (slot-value *aa* 'init) *bb*)",
            "(defparameter *a* #.*aa*) (defparameter *b* #.*bb*)",
            "(and (eq (slot-value *b* 'make) *a*) (eq (slot-value *a* 'init) *b*))",
            "((:create a) (:create b) (:init b) (:init a))",
        ),
        (
            "order-12",
            "(setf (slot-value *bb* 'init) *aa* (slot-value *cc* 'init) *bb*)",
            "(defparameter *c* #.*cc*) (defparameter *b* #.*bb*) (defparameter *a* #.*aa*)",
            "(and (eq (slot-value *c* 'init) *b*) (eq (slot-value *b* 'init) *a*))",
            "((:create c) (:create b) (:create a) (:init a) (:init b) (:init c))",
        ),
        (
            "order-13",
            "(setf (slot-value *bb* 'make) *aa* (slot-value *cc* 'make) *bb* (slot-value *aa* 'init) *cc* (slot-value *bb* 'init) *cc*)",
            "(defparameter *a* #.*aa*) (defparameter *b* #.*bb*) (defparameter *c* #.*cc*)",
            "(and (eq (slot-value *b* 'make) *a*) (eq (slot-value *c* 'make) *b*) (eq (slot-value *a* 'init) *c*) (eq (slot-value *b* 'init) *c*))",
            "((:create a) (:create b) (:create c) (:init c) (:init b) (:init a))",
        ),
    ];
    let mut failures = Vec::new();
    for (name, definitions, forms, checks, events) in cases {
        let source = setup
            .replace("SETUP", definitions)
            .replace("FORMS", forms)
            .replace("CHECKS", checks)
            .replace("EVENTS", events);
        match printed_by_the_load(name, &source) {
            Ok(actual) if actual == "42" => {}
            Ok(actual) => failures.push(format!("{name}: {actual}")),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; ").into())
    }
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
