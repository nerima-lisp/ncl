//! `MACRO-FUNCTION` with its optional environment argument.

use ncl_runtime::Runtime;

fn assert_form(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{source}");
}

const EXPAND_HERE: &str =
    "(defmacro mf-here (name &environment env) (if (macro-function name env) :macro nil))";

#[test]
fn a_nil_environment_is_the_global_environment() {
    assert_form(
        "(progn (defmacro mf-global () 1) (let ((function (macro-function 'mf-global nil))) (list (functionp function) (eq function (macro-function 'mf-global)))))",
        "(T T)",
    );
    assert_form("(macro-function 'car nil)", "NIL");
}

#[test]
fn a_local_macro_is_found_only_through_its_environment() {
    assert_form(
        &format!(
            "(progn {EXPAND_HERE} (eval '(list (macrolet ((mf-local () 1)) (mf-here mf-local)) (mf-here mf-local))))"
        ),
        "(:MACRO NIL)",
    );
}

#[test]
fn a_local_macro_function_expands_its_form() {
    assert_form(
        "(progn (defmacro mf-expand (form &environment env) (list 'quote (funcall (macro-function (car form) env) form env))) (eval '(macrolet ((mf-local (x) (list 'car x))) (mf-expand (mf-local y)))))",
        "(CAR Y)",
    );
}

#[test]
fn a_local_function_hides_a_global_macro() {
    assert_form(
        &format!(
            "(progn {EXPAND_HERE} (defmacro mf-global () 1) (eval '(list (mf-here mf-global) (flet ((mf-global () 2)) (mf-here mf-global)))))"
        ),
        "(:MACRO NIL)",
    );
}

#[test]
fn a_third_argument_is_a_program_error() {
    assert_form(
        "(handler-case (macro-function 'pop nil nil) (program-error () :program-error))",
        ":PROGRAM-ERROR",
    );
}

#[test]
fn malformed_arguments_of_definition_accessors_are_errors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(macro-function 1)",
        "(macro-function 'car '(1))",
        "(setf (macro-function 1) #'car)",
        "(setf (macro-function 'mf-name) 1)",
        "(compiler-macro-function 1)",
        "(compiler-macro-function '(mf-name mf-name))",
        "(compiler-macro-function '(setf 1))",
        "(compiler-macro-function '(setf))",
        "(setf (compiler-macro-function 1) nil)",
        "(setf (compiler-macro-function 'mf-name) 1)",
        "(progn (setf (symbol-plist 'mf-plist) 5) (compiler-macro-function 'mf-plist))",
        "(progn (setf (symbol-plist 'mf-plist) 5) (setf (compiler-macro-function 'mf-plist) nil))",
        "(progn (setf (symbol-plist 'mf-plist) 5) (setf (documentation 'mf-plist 'variable) \"text\"))",
        "(setf (get 1 'a) 1)",
    ] {
        let source = format!("(handler-case (progn (eval '{form}) :accepted) (error () :error))");
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
        assert_eq!(runtime.format_result(value), ":ERROR", "{form}");
    }
}
