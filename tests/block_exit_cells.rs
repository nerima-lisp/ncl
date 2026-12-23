//! Assigned variables stay readable after leaving a handler region.

use std::path::Path;
use std::process::Command;

/// Each source assigns a variable inside a handler region, or past a join that
/// renames its cell, and reads it after control leaves.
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
    (
        "boxed-mid-block",
        "(defun f (p) (let ((x 0)) (block b (if p 1 2) (unwind-protect (progn (setq x 1) (return-from b nil)) (list x))) x)) (f t)",
        "1",
    ),
    (
        "done-flag-in-cleanup",
        "(defun f (p) (let ((done nil)) (block nil (when p (print 0)) (unwind-protect (progn (setq done t) (return 5)) (unless done (print 1)))) done)) (f nil)",
        "T",
    ),
    (
        "return-after-unwind-protect",
        "(defun f (p) (let ((x 0)) (block b (when p 1) (unwind-protect (setq x 1) (list x)) (if p (return-from b nil)) 3) x)) (list (f t) (f nil))",
        "(1 1)",
    ),
    (
        "assigned-parameter",
        "(defun f (x p) (block b (if p 1 2) (unwind-protect (progn (setq x 1) (return-from b nil)) (list x))) x) (f 0 t)",
        "1",
    ),
    (
        "assigned-parameter-closure-exit",
        "(defun f (x p) (block b (if p (funcall #'(lambda () (setf x 7) (return-from b nil)))) 3) x) (f 0 t)",
        "7",
    ),
    (
        "only-outer-if-join",
        "(defun f (p q) (let ((x 0)) (if q (block b (if p 1 2) (unwind-protect (progn (setq x 1) (return-from b 4)) (list x))) 9))) (f t t)",
        "4",
    ),
    (
        "parameter-assigned-after-exit",
        "(list (funcall #'(lambda (x p) (block b (funcall #'(lambda () (if p (return-from b nil)))) (unwind-protect (setq x 6) (list x))) x) 5 t) (funcall #'(lambda (x p) (block b (funcall #'(lambda () (if p (return-from b nil)))) (unwind-protect (setq x 6) (list x))) x) 5 nil))",
        "(5 6)",
    ),
    (
        "catch-join",
        "(defun f (p) (let ((x 0)) (catch 'k (if p (setq x 1)) (throw 'k nil)) x)) (f t)",
        "1",
    ),
    (
        "unwind-protect-join-in-cleanup",
        "(defun f (p) (let ((x 0)) (list (catch 'k (unwind-protect (throw 'k 2) (if p (setq x 1)))) x))) (f t)",
        "(2 1)",
    ),
    (
        "shadowed-at-return-from",
        "(defun f () (let ((x 0)) (block b (setq x 2) (let ((x 10)) (return-from b nil))) x)) (f)",
        "2",
    ),
    (
        "shadowed-cell-at-return-from",
        "(defun f () (let ((x 0)) (block b (catch 'k (setq x 2)) (let ((x 10)) (return-from b nil))) x)) (f)",
        "2",
    ),
    (
        "shadowed-cell-at-go",
        "(defun f () (let ((x 0)) (tagbody (catch 'k (setq x 1)) (let ((x 10)) (go end)) end) x)) (f)",
        "1",
    ),
    (
        "let*-init-assigns",
        "(defun f () (let* ((x 0) (y (catch 'k (if t (setq x 1)) 2))) (list x y))) (f)",
        "(1 2)",
    ),
    (
        "default-captures-assigned-parameter",
        "(defun f (a &optional (b #'(lambda () a))) (setq a 2) (funcall b)) (f 1)",
        "2",
    ),
    (
        "many-boxed-parameters",
        "(defun f (a b c d e &optional g &rest r) (catch 'k (setq a (list a)) (setq e (list e)) (setq g (list g))) (list a b c d e g r)) (f 1 2 3 4 5 6 7 8)",
        "((1) 2 3 4 (5) (6) (7 8))",
    ),
    (
        "boxed-optional-before-keys",
        "(defun f (a &optional b &key k) (catch 'k (setq a (list a)) (setq b (list b)) (setq k (list k))) (list a b k)) (f 1 2 :k 3)",
        "((1) (2) (3))",
    ),
    (
        "exit-from-call-argument",
        "(defun f () (let ((x 0)) (catch 'k (setq x 1)) (block b (list (return-from b)) \
         (setq x 2)) x)) (f)",
        "1",
    ),
    (
        "exit-from-if-test",
        "(defun f () (let ((x 0)) (block b (setq x 1) (if (return-from b) 2 3)) x)) (f)",
        "1",
    ),
    (
        "exit-from-catch-tag",
        "(defun f () (let ((x 0)) (block b (setq x 1) (catch (return-from b) 2)) x)) (f)",
        "1",
    ),
    (
        "exit-from-progv-symbols",
        "(defun f () (let ((x 0)) (block b (setq x 1) (progv (return-from b) nil 2)) x)) (f)",
        "1",
    ),
    (
        "join-after-exiting-block",
        "(defun f () (let ((x 0)) (catch 'k (setq x 1)) (block b (block c (return-from b)) \
         (setq x 2)) x)) (f)",
        "1",
    ),
    (
        "join-after-exiting-arms",
        "(defun f (p) (let ((x 0)) (catch 'k (setq x 1)) (block b (if p (return-from b) \
         (return-from b)) (setq x 2)) x)) (f t)",
        "1",
    ),
    (
        "join-after-exiting-progv",
        "(defun f () (let ((x 0)) (catch 'k (setq x 1)) (block b (progv nil nil \
         (return-from b)) (setq x 2)) x)) (f)",
        "1",
    ),
    (
        "arms-assign-then-exit",
        "(defun f (p) (let ((x 0)) (block b (if p (progn (setq x 1) (return-from b x)) \
         (progn (setq x 2) (return-from b x)))))) (list (f t) (f nil))",
        "(1 2)",
    ),
    (
        "setq-of-exit",
        "(defun f () (let ((x 0)) (block b (setq x (return-from b 5))) x)) (f)",
        "0",
    ),
    (
        "consumers-of-unreached-join",
        "(list (catch 'k (list (progv nil nil (unwind-protect (throw 'k 1))))) \
         (catch 'k (if (progv nil nil (unwind-protect (throw 'k 2))) 3 4)))",
        "(1 2)",
    ),
    (
        "cleanup-exit-in-multiple-value-prog1",
        "(let ((x 0)) (block b (unwind-protect (multiple-value-prog1 (return-from b)) (setq x 7))) x)",
        "7",
    ),
    (
        "cleanup-inside-multiple-value-prog1",
        "(block b (multiple-value-prog1 (unwind-protect (return-from b 1) (print 'cleanup))) 2)",
        "COMMON-LISP-USER:CLEANUP\n1",
    ),
    (
        "cleanup-exit-in-multiple-value-call",
        "(let ((x 0)) (block b (unwind-protect (multiple-value-call #'list (return-from b)) (setq x 7))) x)",
        "7",
    ),
    (
        "cleanup-exit-in-the",
        "(let ((x 0)) (block b (unwind-protect (the t (return-from b)) (setq x 7))) x)",
        "7",
    ),
    (
        "cleanup-exit-in-eval-when",
        "(let ((x 0)) (block b (unwind-protect (eval-when (:execute) (return-from b)) (setq x 7))) x)",
        "7",
    ),
    (
        "cleanup-exit-in-throw-value",
        "(let ((x 0)) (block b (unwind-protect (catch 'k (throw 'k (return-from b))) (setq x 7))) x)",
        "7",
    ),
    (
        "cleanup-exit-in-return-value",
        "(let ((x 0)) (block b (block c (unwind-protect (return-from c (return-from b)) (setq x 7)))) x)",
        "7",
    ),
    (
        "cleanup-inside-the",
        "(let ((x 0)) (list (block b (the t (unwind-protect (return-from b 1) (setq x 7))) 2) x))",
        "(1 7)",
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
