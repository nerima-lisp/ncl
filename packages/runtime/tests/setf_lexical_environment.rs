//! `SETF`, the macros built on it, and `&environment` see local definitions.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check(setup: &[&str], cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    for source in setup {
        runtime.eval(source)?;
    }
    for (source, expected) in cases {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

const GLOBAL_Q: [&str; 2] = [
    "(defmacro q (x) `(car ,x))",
    "(defun (setf q) (v x) (rplaca x (list :setf-function v)) v)",
];

#[test]
fn a_local_function_hides_a_global_macro() -> TestResult {
    check(
        &[
            GLOBAL_Q[0],
            GLOBAL_Q[1],
            "(defun local-q () (let ((c (list 1))) (flet ((q (x) (cdr x))) (setf (q c) 2) c)))",
        ],
        &[
            (
                "(let ((c (list 1))) (flet ((q (x) (cdr x))) (setf (q c) 2) c))",
                "((:SETF-FUNCTION 2))",
            ),
            (
                "(let ((c (list 1))) (labels ((q (x) (cdr x))) (setf (q c) 2) c))",
                "((:SETF-FUNCTION 2))",
            ),
            ("(local-q)", "((:SETF-FUNCTION 2))"),
            ("(flet ((q (x) (cdr x))) (q (list 1 2)))", "(2)"),
            (
                "(macrolet ((q (x) `(car ,x))) (flet ((q (x) (cdr x))) (q (list 1 2))))",
                "(2)",
            ),
            (
                "(flet ((q (x) (cdr x))) (macrolet ((q (x) `(car ,x))) (q (list 1 2))))",
                "1",
            ),
            // The global macro place still works outside the local binding.
            (
                "(let ((c (list 1))) (flet ((q (x) x)) (q c)) (setf (q c) 2) c)",
                "(2)",
            ),
        ],
    )
}

#[test]
fn a_macrolet_place_is_expanded() -> TestResult {
    check(
        &[],
        &[
            (
                "(let ((c (list 1))) (macrolet ((m (x) `(car ,x))) (setf (m c) 2) c))",
                "(2)",
            ),
            (
                "(let ((c (list 1))) (macrolet ((m (x) `(car ,x))) (incf (m c) 5) (push 0 (cdr c)) c))",
                "(6 0)",
            ),
            (
                "(let ((c (list 1))) (macrolet ((m (x) `(car ,x))) (macrolet ((n (x) `(m ,x))) (setf (n c) 3))) c)",
                "(3)",
            ),
            (
                "(let ((c (list 1))) (macrolet ((car (x) `(cdr ,x))) (setf (car c) 4)) c)",
                "(1 . 4)",
            ),
        ],
    )
}

#[test]
fn flet_names_are_not_visible_in_its_definitions() -> TestResult {
    check(
        &[
            "(defmacro q (x) (list 'car x))",
            "(defun g (x) (list :global x))",
        ],
        &[
            ("(flet ((q (x) (cdr x)) (r (x) (q x))) (r (list 1 2)))", "1"),
            (
                "(macrolet ((w (x) (list 'car x))) (flet ((w (x) (cdr x)) (r (x) (w x))) (r (list 1 2))))",
                "1",
            ),
            (
                "(flet ((g (x) (list :local x)) (r (x) (g x))) (r 1))",
                "(:GLOBAL 1)",
            ),
            (
                "(labels ((g (x) (list :local x)) (r (x) (g x))) (r 1))",
                "(:LOCAL 1)",
            ),
        ],
    )
}

#[test]
fn a_local_expander_sees_the_definitions_around_it() -> TestResult {
    check(
        &["(defmacro probe (form &environment env) `(quote ,(macroexpand form env)))"],
        &[
            (
                "(let ((c (list 1))) (macrolet ((a () ''car)) (macrolet ((m (x) (list (a) x))) (setf (m c) 2) c)))",
                "(2)",
            ),
            (
                "(let ((c (list 1))) (symbol-macrolet ((a 'car)) (flet ((f () 0)) (macrolet ((m (x) (list a x))) (setf (m c) (f)) c))))",
                "(0)",
            ),
            (
                "(equal (macrolet ((a () ''car)) (macrolet ((m (x) (list (a) x))) (probe (m c)))) '(car c))",
                "T",
            ),
        ],
    )
}

#[test]
fn a_symbol_macro_place_is_expanded() -> TestResult {
    check(
        &[],
        &[
            (
                "(let ((c (list 1))) (symbol-macrolet ((x (car c))) (setf x 2) (incf x) c))",
                "(3)",
            ),
            (
                "(let ((c (list 1))) (symbol-macrolet ((x (car c))) (decf x) c))",
                "(0)",
            ),
            (
                "(let ((c (list nil))) (symbol-macrolet ((x (car c))) (push 1 x) (pushnew 2 x) (list (pop x) c)))",
                "(2 ((1)))",
            ),
            (
                "(let ((c (list 1 2))) (symbol-macrolet ((x (car c)) (y (cadr c))) (rotatef x y) c))",
                "(2 1)",
            ),
            (
                "(let ((c (list 1 2))) (symbol-macrolet ((x (car c)) (y (cadr c))) (list (shiftf x y 3) c)))",
                "(1 (2 3))",
            ),
            (
                "(let ((c (list 1 2))) (symbol-macrolet ((x (car c)) (y (cadr c))) (psetf x y y x) c))",
                "(2 1)",
            ),
            (
                "(let ((y 0)) (symbol-macrolet ((x y)) (list (setf x 1) x y)))",
                "(1 1 1)",
            ),
            // A variable binding hides the symbol macro.
            (
                "(let ((c (list 1))) (symbol-macrolet ((x (car c))) (let ((x 5)) (setf x 6) (list x c))))",
                "(6 (1))",
            ),
        ],
    )
}

#[test]
fn an_environment_parameter_receives_the_local_definitions() -> TestResult {
    check(
        &[
            "(defmacro probe (form &environment env) `(quote ,(macroexpand form env)))",
            "(defmacro probe-1 (form &environment env) `(quote ,(multiple-value-list (macroexpand-1 form env))))",
            "(defmacro places (place &environment env) (multiple-value-bind (temporaries values stores store access) (get-setf-expansion place env) (declare (ignore temporaries stores store)) `(quote (,(car access) ,values))))",
        ],
        &[
            (
                "(equal (macrolet ((m () ''local)) (probe (m))) ''local)",
                "T",
            ),
            (
                "(equal (symbol-macrolet ((x (car y))) (probe x)) '(car y))",
                "T",
            ),
            (
                "(equal (symbol-macrolet ((x (car y))) (probe-1 x)) '((car y) t))",
                "T",
            ),
            (
                "(equal (macrolet ((m () 1)) (flet ((m () 2)) (probe-1 (m)))) '((m) nil))",
                "T",
            ),
            ("(equal (probe-1 x) '(x nil))", "T"),
            (
                "(equal (symbol-macrolet ((x (car y))) (places x)) '(car (y)))",
                "T",
            ),
            (
                "(macrolet ((m (&environment env) (macroexpand 'x env))) (symbol-macrolet ((x 7)) (m)))",
                "7",
            ),
        ],
    )
}

#[test]
fn a_local_macro_place_reports_a_bad_call() -> TestResult {
    let mut runtime = Runtime::new()?;
    assert!(runtime.eval("(macrolet ((m (x) x)) (setf (m) 1))").is_err());
    Ok(())
}

fn check_under_stress(source: &str) -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(source)?;
    assert_eq!(runtime.format_result(value), "(2)", "{source}");
    Ok(())
}

#[test]
fn a_global_place_survives_collection() -> TestResult {
    check_under_stress("(let ((c (list 1))) (incf (car c)) c)")
}

#[test]
fn a_macrolet_place_survives_collection() -> TestResult {
    check_under_stress("(let ((c (list 1))) (macrolet ((m (x) `(car ,x))) (incf (m c)) c))")
}

#[test]
fn a_symbol_macro_place_survives_collection() -> TestResult {
    check_under_stress("(let ((c (list 1))) (symbol-macrolet ((y (car c))) (incf y) c))")
}
