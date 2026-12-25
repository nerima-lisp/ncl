//! CLHS 3.1.2.1.2.2: a macro function takes two arguments, the form and the
//! environment.

use ncl_runtime::Runtime;

#[test]
fn clos_macro_functions_take_a_form_and_an_environment() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(mapcar (lambda (name) \
           (flet ((outcome (&rest arguments) \
                    (handler-case (progn (apply (macro-function name) arguments) 'accepted) \
                      (program-error () 'program-error) \
                      (error () 'other-error)))) \
             (list (outcome) (outcome (list name)) (outcome (list name) nil nil)))) \
         '(defclass defgeneric define-method-combination defmethod defstruct))";
    let value = runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form} failed: {error}"));
    let rejected = "(PROGRAM-ERROR PROGRAM-ERROR PROGRAM-ERROR)";
    assert_eq!(
        runtime.format_result(value),
        format!("({})", [rejected; 5].join(" "))
    );
}
