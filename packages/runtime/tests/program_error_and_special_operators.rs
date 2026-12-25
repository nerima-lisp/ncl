//! Special operators seen as function names, and ill-formed special forms.

use ncl_runtime::Runtime;

fn assert_all_true(sources: &[&str]) {
    let cases = sources
        .iter()
        .map(|&source| (source, "T"))
        .collect::<Vec<_>>();
    assert_values(&cases);
}

fn assert_values(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for &(source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn a_special_operator_has_a_function_object_that_is_undefined_when_called() {
    assert_all_true(&[
        "(functionp (fdefinition 'if))",
        "(functionp (symbol-function 'setq))",
        "(eq (fdefinition 'quote) (symbol-function 'quote))",
        "(null (macro-function 'if))",
        "(every (lambda (name) (functionp (fdefinition name))) \
                '(block catch eval-when flet function go if labels let let* load-time-value \
                  locally macrolet multiple-value-call multiple-value-prog1 progn progv quote \
                  return-from setq symbol-macrolet tagbody the throw unwind-protect))",
    ]);
    assert_values(&[
        (
            "(handler-case (funcall (fdefinition 'if) t 1) \
               (undefined-function (c) \
                 (list (eq (cell-error-name c) 'if) (cell-error-name c))))",
            "(T IF)",
        ),
        (
            "(handler-case (apply (symbol-function 'progn) nil) \
               (undefined-function (c) \
                 (list (eq (cell-error-name c) 'progn) (cell-error-name c))))",
            "(T PROGN)",
        ),
        (
            "(handler-case (funcall 'let) \
               (undefined-function (c) \
                 (list (eq (cell-error-name c) 'let) (cell-error-name c))))",
            "(T LET)",
        ),
        (
            "(handler-case (mapcar (fdefinition 'if) '(1)) \
               (undefined-function (c) (cell-error-name c)))",
            "IF",
        ),
        (
            "(handler-case (multiple-value-call (fdefinition 'quote) 1) \
               (undefined-function (c) (cell-error-name c)))",
            "QUOTE",
        ),
    ]);
}

#[test]
fn an_ill_formed_special_form_signals_a_program_error_that_keeps_its_reason() {
    assert_all_true(&[
        "(handler-case (eval '(if)) (program-error () t))",
        "(handler-case (compile nil '(lambda () (quote))) (program-error () t))",
        "(handler-case (eval '(symbol-macrolet ((x 10)) (declare (special x)) 20)) \
           (program-error () t))",
        "(progn (defconstant ncl-constant-probe nil) t)",
        "(handler-case (eval '(symbol-macrolet ((ncl-constant-probe 'a)) ncl-constant-probe)) \
           (program-error () t))",
        "(progn (defvar *ncl-special-probe*) t)",
        "(handler-case (eval '(symbol-macrolet ((*ncl-special-probe* 1)) 2)) \
           (program-error () t))",
        "(= 1 (eval '(symbol-macrolet ((ncl-plain-probe 1)) ncl-plain-probe)))",
    ]);
}

#[test]
fn the_report_of_an_ill_formed_special_form_names_the_operator()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let source = "(handler-case (eval '(if)) (program-error (c) (princ-to-string c)))";
    let value = runtime.eval(source)?;
    // The printed string escapes its quotes.
    let report = runtime.format_result(value).replace('\\', "");
    assert!(
        report.contains("WrongNumberOfForms") && report.contains("name: \"if\""),
        "{source}: {report}"
    );
    Ok(())
}

#[test]
fn a_file_with_an_ill_formed_special_form_loads_as_a_program_error() {
    let path = std::env::temp_dir().join(format!("ncl-program-error-{}.lisp", std::process::id()));
    std::fs::write(&path, "(if)").unwrap_or_else(|error| panic!("source: {error}"));
    let source = format!(
        "(handler-case (load \"{}\") (program-error () t))",
        path.display()
    );
    assert_all_true(&[&source]);
    std::fs::remove_file(path).unwrap_or_else(|error| panic!("cleanup: {error}"));
}

#[test]
fn coerce_to_function_rejects_macro_and_special_operator_names() {
    assert_all_true(&[
        "(handler-case (coerce 'if 'function) (type-error () t))",
        "(handler-case (coerce 'when 'function) (type-error () t))",
        "(functionp (coerce 'car 'function))",
    ]);
}

#[test]
fn a_nested_funcall_of_an_undefined_function_survives_collection()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let source = "(handler-case \
                    (funcall #'funcall (lambda () (make-list 1000) (ncl-undefined-probe))) \
                    (undefined-function (c) (cell-error-name c)))";
    let value = runtime.eval(source)?;
    assert_eq!(runtime.format_result(value), "NCL-UNDEFINED-PROBE");
    Ok(())
}
