//! The objects and names that DOCUMENTATION accepts (CLHS 25.2, DOCUMENTATION).

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_forms(cases: &[(&str, &str)]) -> TestResult {
    for (form, expected) in cases {
        let mut runtime = Runtime::new()?;
        runtime.set_gc_stress(true);
        runtime.set_strict_forwarding(true);
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn functions_keep_one_string_for_t_and_function() -> TestResult {
    assert_forms(&[
        ("(documentation #'car t)", "NIL"),
        ("(documentation (lambda () 1) 'function)", "NIL"),
        (
            "(let ((f (lambda () 1)) (g (lambda () 2))) \
               (list (setf (documentation f t) \"f\") (documentation f 'function) \
                     (documentation g t)))",
            "(\"f\" \"f\" NIL)",
        ),
        (
            "(let ((f (lambda () 1))) \
               (setf (documentation f t) \"f\") (setf (documentation f 'function) nil) \
               (documentation f t))",
            "NIL",
        ),
        (
            "(progn (eval '(defmacro doc-macro () nil)) \
               (setf (documentation (macro-function 'doc-macro) t) \"m\") \
               (documentation 'doc-macro 'function))",
            "\"m\"",
        ),
    ])
}

#[test]
fn a_function_name_reads_the_string_of_its_function() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(defun doc-f () 1)) \
               (setf (documentation 'doc-f 'function) \"f\") \
               (list (documentation #'doc-f t) (documentation 'doc-f 'function) \
                     (documentation 'doc-f 'variable)))",
            "(\"f\" \"f\" NIL)",
        ),
        (
            "(progn (eval '(defun (setf doc-g) (new) new)) \
               (setf (documentation '(setf doc-g) 'function) \"g\") \
               (list (documentation '(setf doc-g) 'function) (documentation (fdefinition '(setf doc-g)) t) \
                     (documentation 'doc-g 'function)))",
            "(\"g\" \"g\" NIL)",
        ),
    ])
}

#[test]
fn a_name_keeps_its_string_when_it_gets_a_new_definition() -> TestResult {
    assert_forms(&[
        (
            "(progn (setf (documentation 'doc-later 'function) \"f\") \
               (eval '(defun doc-later () 1)) \
               (documentation 'doc-later 'function))",
            "\"f\"",
        ),
        (
            "(progn (eval '(defun doc-again () 1)) \
               (setf (documentation 'doc-again 'function) \"f\") \
               (eval '(defun doc-again () 2)) \
               (documentation 'doc-again 'function))",
            "\"f\"",
        ),
        (
            "(progn (setf (documentation 'doc-later-class 'type) \"c\") \
               (eval '(defclass doc-later-class () ())) \
               (documentation 'doc-later-class 'type))",
            "\"c\"",
        ),
        (
            "(progn (eval '(defun doc-cleared () 1)) \
               (setf (documentation 'doc-cleared 'function) \"f\") \
               (setf (documentation #'doc-cleared t) nil) \
               (documentation 'doc-cleared 'function))",
            "NIL",
        ),
    ])
}

#[test]
fn every_name_of_a_class_reads_its_string() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(define-condition doc-condition () ())) \
               (setf (documentation 'doc-condition 'type) \"c\") \
               (list (documentation (find-class 'doc-condition) t) \
                     (documentation 'doc-condition 'type)))",
            "(\"c\" \"c\")",
        ),
        (
            "(progn (eval '(defclass doc-named () ())) \
               (setf (find-class 'doc-alias) (find-class 'doc-named)) \
               (setf (documentation 'doc-alias 'type) \"c\") \
               (list (documentation (find-class 'doc-named) t) \
                     (documentation 'doc-named 'type) \
                     (documentation 'doc-alias 'type)))",
            "(\"c\" \"c\" \"c\")",
        ),
        (
            "(progn (setf (documentation (find-class 'ncl-ext::timeout) t) \"c\") \
               (documentation 'ncl-ext::timeout 'type))",
            "\"c\"",
        ),
    ])
}

#[test]
fn a_symbol_that_only_shares_the_text_of_a_class_name_has_its_own_string() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(defclass doc-shared () ())) \
               (setf (documentation 'doc-shared 'type) \"c\") \
               (list (documentation 'doc-shared 'type) (documentation :doc-shared 'type)))",
            "(\"c\" NIL)",
        ),
        (
            "(progn (eval '(define-condition doc-condition () ())) \
               (setf (documentation 'doc-condition 'type) \"c\") \
               (setf (documentation :doc-condition 'type) \"x\") \
               (list (documentation 'doc-condition 'type) \
                     (documentation (find-class 'doc-condition) t)))",
            "(\"c\" \"c\")",
        ),
        (
            "(progn (eval '(define-condition doc-condition () ())) \
               (setf (documentation (find-class 'doc-condition) t) \"c\") \
               (list (documentation 'doc-condition 'type) (documentation :doc-condition 'type)))",
            "(\"c\" NIL)",
        ),
        (
            "(progn (setf (documentation 'integer 'type) \"i\") \
               (list (documentation (find-class 'integer) t) (documentation :integer 'type)))",
            "(\"i\" NIL)",
        ),
        (
            "(progn (setf (documentation 'null 'type) \"n\") \
               (list (documentation 'null 'type) (documentation nil 'type)))",
            "(\"n\" NIL)",
        ),
    ])
}

#[test]
fn setf_names_keep_compiler_macro_strings_apart_from_their_base_symbol() -> TestResult {
    assert_forms(&[
        ("(documentation '(setf doc-h) 'compiler-macro)", "NIL"),
        (
            "(progn (setf (documentation '(setf doc-h) 'compiler-macro) \"setf\") \
               (setf (documentation 'doc-h 'compiler-macro) \"symbol\") \
               (list (documentation '(setf doc-h) 'compiler-macro) \
                     (documentation 'doc-h 'compiler-macro) \
                     (documentation '(setf doc-h) 'function)))",
            "(\"setf\" \"symbol\" NIL)",
        ),
    ])
}

#[test]
fn classes_keep_one_string_for_t_type_and_their_name() -> TestResult {
    assert_forms(&[
        ("(documentation (find-class 'integer) t)", "NIL"),
        (
            "(progn (eval '(defclass doc-class () ())) \
               (setf (documentation (find-class 'doc-class) t) \"c\") \
               (list (documentation (find-class 'doc-class) 'type) \
                     (documentation 'doc-class 'type)))",
            "(\"c\" \"c\")",
        ),
        (
            "(progn (eval '(defstruct doc-struct a)) \
               (setf (documentation 'doc-struct 'type) \"s\") \
               (list (documentation (find-class 'doc-struct) t) \
                     (documentation 'doc-struct 'structure)))",
            "(\"s\" NIL)",
        ),
        (
            "(progn (eval '(deftype doc-type () 'integer)) \
               (setf (documentation 'doc-type 'type) \"t\") (documentation 'doc-type 'type))",
            "\"t\"",
        ),
    ])
}

#[test]
fn methods_keep_a_string_for_t() -> TestResult {
    assert_forms(&[(
        "(progn (eval '(defgeneric doc-generic (x))) \
           (let ((method (eval '(defmethod doc-generic ((x t)) nil)))) \
             (list (documentation method t) (setf (documentation method t) \"m\") \
                   (documentation method t))))",
        "(NIL \"m\" \"m\")",
    )])
}

#[test]
fn unsupported_arguments_signal_a_type_error_on_the_argument() -> TestResult {
    let report = "(type-error (e) (list (type-error-datum e) (type-error-expected-type e)))";
    let subject = "(OR SYMBOL FUNCTION PACKAGE CLASS METHOD)";
    let cases = [
        ("(documentation 1 t)", format!("(1 {subject})")),
        (
            "(documentation '(car f) 'function)",
            format!("((CAR F) {subject})"),
        ),
        (
            "(documentation '(setf f) 'variable)",
            "(VARIABLE (MEMBER FUNCTION COMPILER-MACRO))".to_owned(),
        ),
        (
            "(documentation #'car 'variable)",
            "(VARIABLE (MEMBER T FUNCTION))".to_owned(),
        ),
        (
            "(documentation (find-class 'integer) 'variable)",
            "(VARIABLE (MEMBER T TYPE))".to_owned(),
        ),
        (
            "(progn (eval '(defgeneric doc-generic (x))) \
               (documentation (eval '(defmethod doc-generic ((x t)) nil)) 'variable))",
            "(VARIABLE (MEMBER T))".to_owned(),
        ),
        (
            "(documentation *package* 'type)",
            "(TYPE (MEMBER T))".to_owned(),
        ),
        (
            "(setf (documentation 'doc-f 'function) 1)",
            "(1 (OR NULL STRING))".to_owned(),
        ),
    ];
    for (form, expected) in &cases {
        let form = format!("(handler-case {form} {report})");
        assert_forms(&[(form.as_str(), expected.as_str())])?;
    }
    Ok(())
}
