//! Function entry must not read arguments the caller did not pass.

mod common;

use common::{CliEvalCase, assert_ncl_eval_cases, run_ncl};

#[test]
fn omitted_parameters_past_the_argument_registers_are_not_read_from_the_caller() {
    assert_ncl_eval_cases(&[
        CliEvalCase::new(
            "defaulted-optionals",
            "(progn (defun g (x y &optional (a 0) (b 1) (c 2)) (list x y a b c)) (g 7 8))",
            "(7 8 0 1 2)",
        ),
        CliEvalCase::new(
            "nil-optionals",
            "(progn (defun g (x y &optional a b c) (list x y a b c)) (g 7 8))",
            "(7 8 NIL NIL NIL)",
        ),
        CliEvalCase::new(
            "closure-default",
            "(progn (defun f (q) (flet ((g (x y &optional (a 0) (b 1) (c q)) (list x y a b c))) (g 7 8))) (f 3))",
            "(7 8 0 1 3)",
        ),
        CliEvalCase::new(
            "closure-no-arguments",
            "(progn (defun f (q) (flet ((g (&optional (a 0) (b 1) (c 2) (d 3) (e q)) (list a b c d e))) (g))) (f 3))",
            "(0 1 2 3 3)",
        ),
        CliEvalCase::new(
            "lambda-overflow-optional",
            "(funcall (lambda (a b c d &optional e) (list a b c d e)) 1 2 3 4)",
            "(1 2 3 4 NIL)",
        ),
        CliEvalCase::new(
            "supplied-and-omitted-through-apply",
            "(progn (defun g (x y &optional a b c) (list x y a b c)) (list (g 7 8 9 10 11) (apply (function g) (list 1 2)) (apply (function g) (list 1 2 3 4 5))))",
            "((7 8 9 10 11) (1 2 NIL NIL NIL) (1 2 3 4 5))",
        ),
    ]);
}

#[test]
fn omitted_required_parameters_past_the_argument_registers_do_not_fault() {
    for source in [
        "(progn (defun h (a b c d e) (list a b c d e)) (h 1))",
        "(progn (defun h (a b c d e) (list a b c d e)) (handler-case (h 1) (program-error () :pe)))",
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
    }
}

#[test]
fn a_rest_macro_function_receives_its_arguments() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "rest-macro-function",
        "(progn (setf (macro-function 'mm) (lambda (&rest r) (list 'quote (cadr (car r))))) (eval '(mm 1 2)))",
        "1",
    )]);
}
