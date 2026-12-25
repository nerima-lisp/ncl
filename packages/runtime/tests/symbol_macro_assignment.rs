//! `PSETQ` and `MULTIPLE-VALUE-SETQ` assign symbol macros as `PSETF` and
//! `(SETF (VALUES ...) ...)` do.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check(cases: &[(&str, &str)]) -> TestResult {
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
fn psetq_evaluates_each_place_before_its_value() -> TestResult {
    check(&[
        (
            "(symbol-macrolet ((x (aref a (incf i))) (y (aref a (incf i)))) \
               (let ((a (copy-seq #(0 1 2 3 4 5 6 7 8 9))) (i 0)) \
                 (psetq x (aref a (incf i)) y (aref a (incf i))) \
                 (list a i)))",
            "(#(0 2 2 4 4 5 6 7 8 9) 4)",
        ),
        (
            "(let ((c (list 1 2))) \
               (symbol-macrolet ((x (car c)) (y (cadr c))) (list (psetq x y y x) c)))",
            "(NIL (2 1))",
        ),
    ])
}

#[test]
fn multiple_value_setq_evaluates_every_place_before_the_form() -> TestResult {
    check(&[
        (
            "(let ((i 0) (c (list nil))) \
               (symbol-macrolet ((x (car (progn (incf i) c)))) \
                 (list (multiple-value-setq (x) i) c i)))",
            "(1 (1) 1)",
        ),
        (
            "(let ((order '()) (c (list nil nil))) \
               (symbol-macrolet ((x (car (progn (push :x order) c))) \
                                 (y (cadr (progn (push :y order) c)))) \
                 (multiple-value-setq (x y) (progn (push :form order) (values 1 2))) \
                 (list c (reverse order))))",
            "((1 2) (:X :Y :FORM))",
        ),
        (
            "(let ((a (vector nil nil nil nil)) (i 0)) \
               (symbol-macrolet ((x (aref a (incf i)))) \
                 (multiple-value-setq (x x) (values i 5)) \
                 (list a i)))",
            "(#(NIL 2 5 NIL) 2)",
        ),
    ])
}

#[test]
fn multiple_value_setq_stores_from_left_to_right() -> TestResult {
    check(&[(
        "(let ((a 0)) (list (multiple-value-setq (a a) (values 1 2)) a))",
        "(1 2)",
    )])
}

#[test]
fn multiple_value_setq_assigns_an_unbound_special_variable() -> TestResult {
    check(&[
        ("(progn (defvar *unset*) (boundp '*unset*))", "NIL"),
        ("(list (multiple-value-setq (*unset*) 3) *unset*)", "(3 3)"),
    ])
}

#[test]
fn assignments_through_symbol_macros_survive_collection() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let ((c (list 1 2))) \
           (symbol-macrolet ((x (car c)) (y (cadr c))) \
             (psetq x y y x) \
             (multiple-value-setq (x y) (values (+ x 10) y)) \
             c))",
    )?;
    assert_eq!(runtime.format_result(value), "(12 1)");
    Ok(())
}

#[test]
fn define_symbol_macro_does_not_evaluate_the_expansion() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (form, expected) in [
        ("(defvar *evaluations* 0)", "*EVALUATIONS*"),
        (
            "(define-symbol-macro counter (incf *evaluations*))",
            "COUNTER",
        ),
        ("*evaluations*", "0"),
        ("(define-symbol-macro missing no-such-variable)", "MISSING"),
    ] {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}
