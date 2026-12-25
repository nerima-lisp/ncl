//! Function entry must not read arguments the caller did not pass.

mod common;

use common::{CliEvalCase, assert_eval_with_stress, assert_ncl_eval_cases};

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

fn rejected(name: &str, definition: &str, calls: &[&str]) -> CliEvalCase {
    let forms = calls
        .iter()
        .map(|call| format!("(handler-case {call} (program-error () :pe))"))
        .collect::<Vec<_>>()
        .join(" ");
    let expected = vec![":PE"; calls.len()].join(" ");
    CliEvalCase::new(
        name,
        format!("(progn {definition} (list {forms}))"),
        format!("({expected})"),
    )
}

const SIX: &str = "(defun six (a b c d e f) (list a b c d e f))";

#[test]
fn a_wrong_number_of_required_arguments_signals_program_error() {
    assert_ncl_eval_cases(&[
        rejected(
            "one-required",
            "(defun f (x) x)",
            &["(funcall #'f)", "(f 1 2)", "(apply #'f '(1 2))"],
        ),
        rejected("no-parameters", "(defun f () 1)", &["(f 1)"]),
        rejected(
            "past-the-argument-registers",
            SIX,
            &["(six 1)", "(six 1 2 3 4 5)", "(six 1 2 3 4 5 6 7)"],
        ),
        rejected(
            "omitted-fifth",
            "(defun h (a b c d e) (list a b c d e))",
            &["(h 1)"],
        ),
    ]);
}

#[test]
fn a_wrong_number_of_arguments_around_lambda_list_keywords_signals_program_error() {
    assert_ncl_eval_cases(&[
        rejected(
            "optional",
            "(defun f (a &optional b) (list a b))",
            &["(f)", "(f 1 2 3)"],
        ),
        rejected("rest", "(defun f (a &rest r) (list a r))", &["(f)"]),
        rejected("key", "(defun f (a &key b) (list a b))", &["(f)"]),
        rejected(
            "empty-key",
            "(defun f (&key) 1)",
            &["(f :b 1)", "(f nil nil)", "(f :b 1 :allow-other-keys nil)"],
        ),
        rejected(
            "leftmost-allow-other-keys",
            "(defun f (&key a) a)",
            &[
                "(f :allow-other-keys nil :allow-other-keys t :b 1)",
                "(f :b 1 :allow-other-keys nil :allow-other-keys t)",
                "(funcall (complement #'(lambda (&key) t)) :allow-other-keys nil :allow-other-keys t :foo t)",
            ],
        ),
        rejected(
            "local-empty-key",
            "(defun run () (flet ((f (&key) 1)) (f :b 1)))",
            &["(run)"],
        ),
    ]);
}

#[test]
fn closures_and_generated_functions_check_their_arguments() {
    assert_ncl_eval_cases(&[
        rejected(
            "closure",
            "(defun make (n) (lambda (x) (+ x n)))",
            &["(funcall (make 1))", "(funcall (make 1) 1 2)"],
        ),
        rejected(
            "labels",
            "(defun run (mode n) (labels ((ev (k) (if (= k 0) n (od (- k 1)))) (od (k) (if (= k 0) n (ev (- k 1))))) (if (= mode 0) (ev) (od 1 2))))",
            &["(run 0 1)", "(run 1 1)"],
        ),
        rejected(
            "defstruct",
            "(defstruct sd a)",
            &["(sd-p)", "(sd-a)", "(copy-sd)"],
        ),
        rejected(
            "macro-function",
            "(defmacro m (x) x)",
            &[
                "(funcall (macro-function 'm))",
                "(funcall (macro-function 'm) '(m 1))",
                "(funcall (macro-function 'm) '(m 1) nil nil)",
            ],
        ),
    ]);
}

#[test]
fn a_rejected_call_unwinds_through_unwind_protect() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "unwind-protect",
        "(progn (defparameter *cleaned* nil) (defun f (x) x) (list (handler-case (unwind-protect (f) (setq *cleaned* t)) (program-error () :pe)) *cleaned*))",
        "(:PE T)",
    )]);
}

#[test]
fn a_rejected_call_survives_gc_stress() {
    assert_eval_with_stress(
        &format!("(progn {SIX} (handler-case (six 1) (program-error () :pe)))"),
        ":PE",
    );
}

#[test]
fn calls_at_the_bounds_of_the_lambda_list_are_accepted() {
    assert_ncl_eval_cases(&[
        CliEvalCase::new(
            "optional-bounds",
            "(progn (defun f (a &optional b) (list a b)) (list (f 1) (f 1 2)))",
            "((1 NIL) (1 2))",
        ),
        CliEvalCase::new(
            "rest-bounds",
            "(progn (defun f (&rest r) (length r)) (list (f) (f 1 2 3 4 5 6 7 8 9 10)))",
            "(0 10)",
        ),
        CliEvalCase::new(
            "empty-key",
            "(progn (defun f (&key) 1) (list (f) (f :allow-other-keys t)))",
            "(1 1)",
        ),
        CliEvalCase::new(
            "leftmost-allow-other-keys",
            "(progn (defun f (&key a) a) (f :b 1 :allow-other-keys t :allow-other-keys nil :a 2))",
            "2",
        ),
        CliEvalCase::new(
            "empty-key-allowing-others",
            "(progn (defun f (&key &allow-other-keys) 1) (list (f :b 1) (f :b 1 :allow-other-keys nil)))",
            "(1 1)",
        ),
        CliEvalCase::new(
            "macro-function-with-environment",
            "(progn (defmacro m (x) x) (funcall (macro-function 'm) '(m 1) nil))",
            "1",
        ),
    ]);
}

#[test]
fn a_rest_macro_function_receives_its_arguments() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "rest-macro-function",
        "(progn (setf (macro-function 'mm) (lambda (&rest r) (list 'quote (cadr (car r))))) (eval '(mm 1 2)))",
        "1",
    )]);
}
