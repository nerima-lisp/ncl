//! CLHS BUILT-IN-CLASS: DEFCLASS signals an error for a built-in class, both as
//! the class to define and as a superclass, and leaves the classes alone.

use ncl_runtime::Runtime;
use ncl_sys::Word;

fn eval(runtime: &mut Runtime, form: &str) -> Word {
    runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form} failed: {error}"))
}

const BUILT_IN_CLASSES: &str = "'(t number integer float symbol list cons null sequence array \
     vector string function hash-table stream package pathname character)";

#[test]
fn defclass_does_not_redefine_a_built_in_class() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let accepted = eval(
        &mut runtime,
        &format!(
            "(let ((accepted nil)) \
               (dolist (name {BUILT_IN_CLASSES} accepted) \
                 (let ((class (find-class name))) \
                   (unless (and (handler-case (progn (eval (list 'defclass name nil nil)) nil) \
                                  (error () t)) \
                                (eq class (find-class name))) \
                     (push name accepted)))))"
        ),
    );
    assert_eq!(accepted, Word::NIL);
}

#[test]
fn defclass_does_not_specialize_a_built_in_class() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let accepted = eval(
        &mut runtime,
        &format!(
            "(let ((accepted nil)) \
               (dolist (name {BUILT_IN_CLASSES} accepted) \
                 (let ((class (gensym)) (missing (gensym))) \
                   (unless (and (handler-case \
                                    (progn (eval (list 'defclass class (list missing name) nil)) \
                                           nil) \
                                  (error () t)) \
                                (handler-case \
                                    (progn (eval (list 'defclass class (list name) nil)) nil) \
                                  (error () t)) \
                                (null (find-class class nil)) \
                                (null (find-class missing nil))) \
                     (push name accepted)))))"
        ),
    );
    assert_eq!(accepted, Word::NIL);
}

#[test]
fn generic_functions_dispatch_after_a_rejected_redefinition() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = eval(
        &mut runtime,
        "(progn \
           (dolist (name '(t integer function)) \
             (handler-case (eval (list 'defclass name nil nil)) (error () nil))) \
           (eval '(defgeneric ncl-after-rejection (x) \
                    (:method-combination + :most-specific-last) \
                    (:method + ((x integer)) 1) (:method + ((x t)) 2))) \
           (eval '(eql (ncl-after-rejection 7) 3)))",
    );
    assert_eq!(result, Word::TRUE);
}
