//! `MACROLET` expanders are compiled like `DEFMACRO` expanders.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check(setup: &[&str], cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    for source in setup {
        runtime.eval(source)?;
    }
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

#[test]
fn an_expander_body_uses_macros_and_special_operators() -> TestResult {
    check(
        &[],
        &[
            (
                "(macrolet ((m () (multiple-value-bind (a b) (values 1 2) (list '+ a b)))) (m))",
                "3",
            ),
            (
                "(macrolet ((m () (list 'quote (multiple-value-list (values 1 2))))) (m))",
                "(1 2)",
            ),
            (
                "(macrolet ((m (&rest xs) (cons '+ (loop for x in xs collect (* 2 x))))) (m 1 2 3))",
                "12",
            ),
            (
                "(macrolet ((m (x) (let ((y (list x x))) (cond ((consp x) x) (t (cons '* y)))))) (m 3))",
                "9",
            ),
            (
                "(macrolet ((m () (flet ((twice (x) (* 2 x))) (twice 4)))) (m))",
                "8",
            ),
            (
                "(macrolet ((m () (labels ((sum (n) (if (= n 0) 0 (+ n (sum (- n 1)))))) (sum 4)))) (m))",
                "10",
            ),
            (
                "(macrolet ((m (&rest xs) (list 'quote (mapcar (lambda (x) (list x)) xs)))) (m 1 2))",
                "((1) (2))",
            ),
            (
                "(macrolet ((m () (let ((n 0)) (dolist (x '(1 2 3)) (setq n (+ n x))) n))) (m))",
                "6",
            ),
        ],
    )
}

#[test]
fn a_macro_lambda_list_shadows_a_symbol_macro_in_its_defaults() -> TestResult {
    check(
        &[],
        &[
            (
                "(symbol-macrolet ((x 1)) (macrolet ((m ((x) &optional (y x)) (list 'quote y))) (m (7))))",
                "7",
            ),
            (
                "(symbol-macrolet ((x 1)) (macrolet ((m (&whole x &optional (y x)) (list 'quote (equal y (list 'm))))) (m)))",
                "T",
            ),
        ],
    )
}

#[test]
fn an_expander_queries_types_in_its_environment() -> TestResult {
    check(
        &[],
        &[
            (
                "(macrolet ((%f (&environment e) (list 'quote (multiple-value-list (subtypep 'bit 'integer e))))) (%f))",
                "(T T)",
            ),
            (
                "(macrolet ((%f (&environment e) (multiple-value-bind (s g) (subtypep nil (type-of e)) (or (not g) s)))) (%f))",
                "T",
            ),
            (
                "(macrolet ((%f (&environment e) (car (multiple-value-list (typep 0 'bit e))))) (%f))",
                "T",
            ),
        ],
    )
}

#[test]
fn an_expander_takes_a_macro_lambda_list_and_a_macro_body() -> TestResult {
    check(
        &[],
        &[
            (
                "(macrolet ((m ((a b) &key (c 3) d) (list 'quote (list a b c d)))) (m (1 2) :d 4))",
                "(1 2 3 4)",
            ),
            (
                "(macrolet ((m (&whole form a &optional (b 5) &body body) (list 'quote (list (length form) a b body)))) (m 1 2 3 4))",
                "(5 1 2 (3 4))",
            ),
            (
                "(macrolet ((m (a . rest) (list 'quote (list a rest)))) (m 1 2 3))",
                "(1 (2 3))",
            ),
            (
                "(macrolet ((m (x) \"Documentation.\" (declare (ignorable x)) (return-from m 7) 8)) (m 1))",
                "7",
            ),
            (
                "(macrolet ((m (x) (declare (ignorable x)) \"Documentation.\" 9)) (m 1))",
                "9",
            ),
            ("(macrolet ((m (x) \"text\")) (m 1))", "\"text\""),
        ],
    )
}

#[test]
fn the_environment_parameter_can_follow_a_rest_parameter() -> TestResult {
    check(
        &[
            "(defmacro w-rest (&rest p &environment env) (list 'quote (list p (macroexpand '(local) env))))",
            "(defmacro w-body (x &body body &environment env) (list 'quote (list x body (macroexpand '(local) env))))",
        ],
        &[
            ("(macrolet ((local () 5)) (w-rest 1 2))", "((1 2) 5)"),
            ("(macrolet ((local () 5)) (w-body 1 2 3))", "(1 (2 3) 5)"),
            (
                "(macrolet ((local () 5)) (macrolet ((m (&rest p &environment env) (list 'quote (list p (macroexpand '(local) env))))) (m 1 2)))",
                "((1 2) 5)",
            ),
        ],
    )
}

#[test]
fn an_expander_sees_the_definitions_around_the_form_only() -> TestResult {
    check(
        &[
            "(defmacro a () ''car)",
            "(defun helper (x) (list :global x))",
        ],
        &[
            (
                "(let ((c (list 1))) (macrolet ((a () ''cdr) (m (x) (list (a) x))) (m c)))",
                "1",
            ),
            (
                "(let ((c (list 1))) (macrolet ((m (x) (list (a) x)) (a () ''cdr)) (m c)))",
                "1",
            ),
            (
                "(let ((c (list 1 2))) (macrolet ((a () ''cdr)) (macrolet ((m (x) (list (a) x))) (m c))))",
                "(2)",
            ),
            (
                "(let ((c (list 1 2))) (symbol-macrolet ((op 'cdr)) (macrolet ((m (x) (list op x))) (m c))))",
                "(2)",
            ),
            (
                "(macrolet ((m () (list 'quote (helper 1)))) (m))",
                "(:GLOBAL 1)",
            ),
            // The expansion, unlike the expander, sees the siblings.
            ("(macrolet ((one () 1) (m () '(one))) (m))", "1"),
            (
                "(macrolet ((count-down (n) (if (= n 0) :done (list 'count-down (- n 1))))) (count-down 3))",
                ":DONE",
            ),
        ],
    )
}

#[test]
fn an_expander_is_shared_by_setf_and_macroexpand() -> TestResult {
    check(
        &[],
        &[
            (
                "(let ((c (list 1))) (macrolet ((m (x) (multiple-value-bind (op) (values 'car) (list op x)))) (setf (m c) 2) (incf (m c)) c))",
                "(3)",
            ),
            (
                "(macrolet ((m (&environment env) (list 'quote (multiple-value-list (macroexpand-1 '(n 1) env))))) (macrolet ((n (x) (loop repeat 2 collect x))) (m)))",
                "((1 1) T)",
            ),
        ],
    )
}

#[test]
fn a_failed_expander_leaves_nothing_behind() -> TestResult {
    let mut runtime = Runtime::new()?;
    for body in [
        "(w1-absent)",
        "(car 7)",
        "(error \"boom\")",
        "(funcall (lambda () (error \"boom\")))",
        "(multiple-value-bind (a) (car 7) a)",
    ] {
        let source = format!("(macrolet ((m () {body})) (m))");
        assert!(runtime.eval(&source).is_err(), "{source}");
        let value = runtime.eval("(list (when t 1) 2)")?;
        assert_eq!(runtime.format_result(value), "(1 2)", "{source}");
    }
    Ok(())
}

#[test]
fn a_handler_receives_the_error_of_an_expander() -> TestResult {
    check(
        &[],
        &[
            (
                "(handler-case (eval '(macrolet ((m () (error \"boom\"))) (m))) (error () :caught))",
                ":CAUGHT",
            ),
            (
                "(catch 'out (eval '(macrolet ((m () (throw 'out 5))) (list (m)))))",
                "5",
            ),
            ("(+ 20 22)", "42"),
        ],
    )
}

#[test]
fn a_malformed_expander_is_rejected_where_it_is_defined() -> TestResult {
    let mut runtime = Runtime::new()?;
    for source in [
        "(macrolet ((m (&rest) 1)) 2)",
        "(macrolet ((m () (return-from outside 1))) 2)",
        "(macrolet ((m () . 1)) 2)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
        let value = runtime.eval("42")?;
        assert_eq!(runtime.format_result(value), "42", "{source}");
    }
    Ok(())
}

#[test]
fn an_expander_survives_collection() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let source = "(let ((c (list 1 2))) (macrolet ((a () ''cdr)) (macrolet ((m (x &rest more) (multiple-value-bind (op) (values (a)) (list 'list (list op x) (cons '+ more))))) (m c 3 4))))";
    let value = runtime.eval(source)?;
    assert_eq!(runtime.format_result(value), "((2) 7)");
    Ok(())
}
