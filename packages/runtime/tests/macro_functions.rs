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
