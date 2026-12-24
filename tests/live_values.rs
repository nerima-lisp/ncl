//! Values that stay live where the block order does not show it.

mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

#[test]
fn a_value_written_in_a_loop_survives_the_later_blocks() {
    assert_ncl_eval_cases(&[
        CliEvalCase::new(
            "dolist",
            "(progn (defun f () (let ((a nil)) (dolist (x '(1 2)) (funcall #'(lambda () (setf a x)))) a)) (f))",
            "2",
        ),
        CliEvalCase::new(
            "unwind-protect-in-dolist",
            "(progn (defun f () (let ((a (list 1))) (dolist (x '(1 2)) (unwind-protect (funcall #'(lambda () (setq a x))) 0)) a)) (f))",
            "2",
        ),
        CliEvalCase::new(
            "cleanup-reads-the-value",
            "(progn (defun f () (let ((a (list 1)) (seen (list nil))) (dolist (x '(1 2)) (unwind-protect (funcall #'(lambda () (setq a x))) (rplaca seen (cons a (car seen))))) (list a (car seen)))) (f))",
            "(2 (2 1))",
        ),
        CliEvalCase::new(
            "go-loop",
            "(progn (defun f () (let ((a nil) (l '(1 2))) (block nil (tagbody top (if (endp l) (go end)) (funcall #'(lambda () (setf a l))) (setq l (cdr l)) (go top) end) nil) a)) (f))",
            "(2)",
        ),
        CliEvalCase::new(
            "dotimes",
            "(progn (defun f () (let ((a nil)) (dotimes (l 3) (funcall #'(lambda () (setf a l)))) a)) (f))",
            "2",
        ),
        CliEvalCase::new(
            "do",
            "(progn (defun f () (let ((a nil)) (do ((l 3 (- l 1))) ((eql l 0)) (funcall #'(lambda () (setf a l)))) a)) (f))",
            "1",
        ),
        CliEvalCase::new(
            "parameter-after-go",
            "(progn (defun f (p) (block nil (tagbody (if p (go end)) (values) end) nil) p) (list (f nil) (f 4)))",
            "(NIL 4)",
        ),
        CliEvalCase::new(
            "closure-after-go",
            "(progn (defun f () (let ((a nil)) (tagbody (go end) end) (block nil (tagbody (funcall #'(lambda () (setf a 1))) end) nil) a)) (f))",
            "1",
        ),
    ]);
}

#[test]
fn a_lambda_of_many_calls_fits_its_frame() {
    let calls = "(list 1 2 3 4) ".repeat(1_600);
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "many-calls",
        format!("(funcall (lambda () {calls}))"),
        "(1 2 3 4)",
    )]);
}
