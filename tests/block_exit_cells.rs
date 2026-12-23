//! Assigned variables stay readable after a non-local exit from their BLOCK.

use std::path::Path;
use std::process::Command;

/// Each source assigns a captured variable inside a block that a closure
/// leaves through RETURN-FROM, past a join that renames the variable's cell.
const CASES: &[(&str, &str, &str)] = &[
    (
        "handler-in-if",
        "(defun f () (let* ((aborted nil) r) (block aborted (setf r (if (car (list t)) \
         (handler-bind ((error #'(lambda (c) (setf aborted t) (setf r (list c)) \
         (return-from aborted nil)))) (error \"x\")) 3))) aborted)) (f)",
        "T",
    ),
    (
        "handler-in-unassigned-if",
        "(defun f () (let ((a nil)) (block b (if (car (list t)) (handler-bind \
         ((error #'(lambda (c) (setf a t) (return-from b nil)))) (error \"x\")) 3)) a)) \
         (f)",
        "T",
    ),
    (
        "both-arms",
        "(defun f (p) (let ((a nil)) (block b (if p (funcall #'(lambda () (setf a t) \
         (return-from b nil))) 3)) a)) (list (f nil) (f t))",
        "(NIL T)",
    ),
    (
        "else-arm",
        "(defun f (p) (let ((a nil)) (block b (if p 3 (funcall #'(lambda () (setf a t) \
         (return-from b nil))))) a)) (f nil)",
        "T",
    ),
    (
        "when-then-more",
        "(defun f (p) (let ((a nil)) (block b (when p (funcall #'(lambda () (setf a t) \
         (return-from b nil)))) 3) a)) (f t)",
        "T",
    ),
    (
        "cond",
        "(defun f (p) (let ((a nil)) (block b (cond (p (funcall #'(lambda () (setf a t) \
         (return-from b nil)))) (t 3))) a)) (f t)",
        "T",
    ),
    (
        "tagbody",
        "(defun f () (let ((a nil)) (block b (tagbody (funcall #'(lambda () (setf a t) \
         (return-from b nil))))) a)) (f)",
        "T",
    ),
    (
        "dolist",
        "(defun f () (let ((a nil)) (block b (dolist (x '(1 2)) (funcall #'(lambda () \
         (setf a t) (return-from b nil))))) a)) (f)",
        "T",
    ),
    (
        "top-level",
        "(let ((a nil)) (block b (if (car (list t)) (funcall #'(lambda () \
         (setf a t) (return-from b nil))) 3)) a)",
        "T",
    ),
    (
        "do-entry-shape",
        "(defvar *vals* '(nil))\n\
         (defvar *ce* t)\n\
         (defun f (form) (let* ((aborted nil) r) (block aborted (setf r (flet ((%do () \
         (multiple-value-list (eval form)))) (if *ce* (handler-bind ((style-warning \
         #'(lambda (c) (muffle-warning c))) (error #'(lambda (c) (setf aborted t) \
         (setf r (list c)) (return-from aborted nil)))) (%do)) (%do))))) \
         (or aborted (not (equal r *vals*)))))\n\
         (list (f '(values nil)) (f '(error \"x\")))",
        "(NIL T)",
    ),
];

#[test]
fn block_exit_reads_the_assigned_variable() {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for (name, source, expected) in CASES {
        let path = directory.join(format!("block_exit_cells-{name}.lisp"));
        std::fs::write(&path, source)
            .unwrap_or_else(|error| panic!("cannot write {name}: {error}"));
        let output = Command::new(env!("CARGO_BIN_EXE_ncl"))
            .arg("--load")
            .arg(&path)
            .output()
            .unwrap_or_else(|error| panic!("ncl failed to start: {error}"));
        assert!(
            output.status.success(),
            "{name}: {} stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            *expected,
            "{name}"
        );
    }
}
