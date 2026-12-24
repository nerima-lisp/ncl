//! Calling macro functions as ordinary functions.
use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for &(source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn a_standard_macro_function_takes_a_form_and_an_environment()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((accepted nil)) \
               (dolist (name '(and case cond defmacro defun defvar destructuring-bind prog1 \
                               psetf return setf when) \
                             accepted) \
                 (dolist (arguments (list '() (list (list name)) (list (list name) nil nil))) \
                   (unless (eq :program-error \
                               (handler-case (apply (macro-function name) arguments) \
                                 (program-error () :program-error) \
                                 (error () :other-error))) \
                     (push (cons name (length arguments)) accepted)))))",
            "NIL",
        ),
        (
            "(eval (funcall (macro-function 'when) '(when t 1 2) nil))",
            "2",
        ),
    ])
}

#[test]
fn a_macro_definition_runs_its_body_in_a_block_of_its_name()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn (defmacro early (x) (return-from early (list 'quote x)) (error \"late\")) \
                    (eval '(early (a b))))",
            "(A B)",
        ),
        (
            "(progn (defmacro documented () (declare) \"documentation\" (declare) t) \
                    (eval '(documented)))",
            "T",
        ),
        (
            "(progn (defun target (x) x) \
                    (define-compiler-macro target (&whole form x) \
                      (declare (ignore x)) \
                      (return-from target form)) \
                    (let ((form '(target 1))) \
                      (eq form (funcall (compiler-macro-function 'target) form nil))))",
            "T",
        ),
        (
            "(progn (define-compiler-macro (setf target) (value x) \
                      (return-from target (list 'list value x))) \
                    (funcall (compiler-macro-function '(setf target)) \
                             '(funcall #'(setf target) 1 2) nil))",
            "(LIST 1 2)",
        ),
    ])
}

#[test]
fn lambda_and_step_have_macro_functions() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(equal (macroexpand-1 '(lambda (x) x)) '(function (lambda (x) x)))",
            "T",
        ),
        ("(funcall (eval (macroexpand '(lambda () 10))))", "10"),
        ("(funcall (lambda (x) (+ x 1)) 2)", "3"),
        ("(multiple-value-list (step (values 1 2)))", "(1 2)"),
    ])
}
