//! Evaluation tests for user-defined SETF places.

use ncl_runtime::Runtime;

#[test]
fn defined_expander_returns_five_values_through_get_setf_expansion() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defun w1-expander-place (object) (car object))")
        .unwrap_or_else(|error| panic!("define accessor: {error}"));
    runtime
        .eval(
            "(define-setf-expander w1-expander-place (object)
        (values '(w1-temp) (list object) '(w1-store)
                '(progn (rplaca w1-temp w1-store) w1-store) '(car w1-temp)))",
        )
        .unwrap_or_else(|error| panic!("define expander: {error}"));
    let expansion = runtime
        .eval(
            "(multiple-value-bind (temps forms stores writer reader)
        (get-setf-expansion '(w1-expander-place target))
        (list (equal temps '(w1-temp)) (equal forms '(target))
              (equal stores '(w1-store))
              (equal writer '(progn (rplaca w1-temp w1-store) w1-store))
              (equal reader '(car w1-temp))))",
        )
        .unwrap_or_else(|error| panic!("get setf expansion: {error}"));
    assert_eq!(runtime.format_result(expansion), "(T T T T T)");
}

#[test]
fn defsetf_cons_definition_keeps_using_the_legacy_place_path() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defun w1-defsetf-place (object) (car object))")
        .unwrap_or_else(|error| panic!("define accessor: {error}"));
    runtime
        .eval("(defun w1-defsetf-update (object value) (rplaca object value) value)")
        .unwrap_or_else(|error| panic!("define updater: {error}"));
    runtime
        .eval("(defsetf w1-defsetf-place w1-defsetf-update)")
        .unwrap_or_else(|error| panic!("define defsetf: {error}"));
    let result = runtime
        .eval(
            "(let ((x (list 1)))
        (list (setf (w1-defsetf-place x) 7) (incf (w1-defsetf-place x)) x))",
        )
        .unwrap_or_else(|error| panic!("update defsetf place: {error}"));
    assert_eq!(runtime.format_result(result), "(7 8 (8))");
}
