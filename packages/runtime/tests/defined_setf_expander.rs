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

fn define_place(runtime: &mut Runtime, forms: &str) {
    let definition = format!(
        "(define-setf-expander w1-place (object) \
         (values '(w1-temp) {forms} '(w1-store) \
                 '(progn (rplaca w1-temp w1-store) w1-store) '(car w1-temp)))"
    );
    runtime
        .eval(&definition)
        .unwrap_or_else(|error| panic!("define expander: {error}"));
}

#[test]
fn defined_expander_updates_setf_and_incf_in_successive_evaluations() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    define_place(&mut runtime, "(list object)");
    for (form, expected) in [
        (
            "(let ((x (list 1))) (list (setf (w1-place x) 7) (car x)))",
            "(7 7)",
        ),
        (
            "(let ((x (list 1))) (list (incf (w1-place x) 3) (car x)))",
            "(4 4)",
        ),
        (
            "(let ((x (list 2))) (list (setf (w1-place x) 9) (car x)))",
            "(9 9)",
        ),
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{form}");
    }
}

#[test]
fn defined_expander_nested_closure_survives_gc_stress() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    define_place(&mut runtime, "(mapcar (lambda (x) x) (list object))");
    runtime.set_gc_stress(true);
    let result = runtime
        .eval("(let ((x (list 1))) (list (setf (w1-place x) 7) (car x)))")
        .unwrap_or_else(|error| panic!("nested closure: {error}"));
    assert_eq!(runtime.format_result(result), "(7 7)");
}

#[test]
fn defined_expander_error_returns_err() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(define-setf-expander w1-broken (object) (error \"expander-marker\"))")
        .unwrap_or_else(|error| panic!("define expander: {error}"));
    let error = runtime
        .eval("(let ((x (list 1))) (setf (w1-broken x) 7))")
        .err()
        .unwrap_or_else(|| panic!("expander must fail"));
    assert!(error.to_string().contains("expander-marker"), "{error}");
}

#[test]
fn defined_expander_catches_its_own_throw() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    define_place(
        &mut runtime,
        "(catch 'w1-tag (throw 'w1-tag (list object)))",
    );
    let result = runtime
        .eval("(let ((x (list 1))) (list (setf (w1-place x) 7) (car x)))")
        .unwrap_or_else(|error| panic!("caught throw: {error}"));
    assert_eq!(runtime.format_result(result), "(7 7)");
}
