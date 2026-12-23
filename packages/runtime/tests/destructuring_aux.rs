//! `&aux` in destructuring lambda lists (CLHS 3.4.4 and 3.4.5).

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
fn destructuring_bind_aux_variables_take_their_init_forms() -> TestResult {
    assert_forms(&[
        (
            "(multiple-value-list (destructuring-bind (x &aux y) '(:foo) (values x y)))",
            "(:FOO NIL)",
        ),
        (
            "(multiple-value-list \
               (destructuring-bind (x &aux (y (list x))) '(:foo) (values x y)))",
            "(:FOO (:FOO))",
        ),
        (
            "(destructuring-bind (&aux (a 1) (b (+ a 1)) (c) d) nil (list a b c d))",
            "(1 2 NIL NIL)",
        ),
        ("(destructuring-bind (x &aux) '(1) x)", "1"),
    ])
}

#[test]
fn aux_variables_follow_every_other_parameter_section() -> TestResult {
    assert_forms(&[
        (
            "(destructuring-bind (a &optional (b 5) &aux (c (+ a b))) '(1) (list a b c))",
            "(1 5 6)",
        ),
        (
            "(destructuring-bind (a &rest more &aux (n (length more))) '(1 2 3) (list a more n))",
            "(1 (2 3) 2)",
        ),
        (
            "(destructuring-bind (&optional a &rest more &aux (n (length more))) '(1 2 3) \
               (list a more n))",
            "(1 (2 3) 2)",
        ),
        (
            "(destructuring-bind (&key (a 1) &aux (b (* a 2))) '(:a 4) (list a b))",
            "(4 8)",
        ),
        (
            "(destructuring-bind (&rest all &key a &allow-other-keys &aux (n (length all))) \
                 '(:a 4 :z 5) \
               (list a n))",
            "(4 4)",
        ),
        (
            "(destructuring-bind (&optional o &key a &aux (b (list o a))) '(1 :a 2) b)",
            "(1 2)",
        ),
        (
            "(destructuring-bind (&whole form a &aux (n (length form))) '(9) (list a n))",
            "(9 1)",
        ),
    ])
}

#[test]
fn nested_patterns_bind_their_own_aux_variables() -> TestResult {
    assert_forms(&[(
        "(destructuring-bind ((a &aux (b (+ a 1))) c &aux (d (+ b c))) '((1) 10) (list a b c d))",
        "(1 2 10 12)",
    )])
}

#[test]
fn defmacro_accepts_aux_variables() -> TestResult {
    assert_forms(&[(
        "(progn (eval '(defmacro aux-probe (x &aux (twice (list '* 2 x))) (list 'list x twice))) \
                (eval '(aux-probe 21)))",
        "(21 42)",
    )])
}

#[test]
fn surplus_elements_are_rejected_before_aux_init_forms_run() -> TestResult {
    assert_forms(&[(
        "(let ((ran nil)) \
           (list (handler-case (destructuring-bind (x &aux (y (setq ran t))) '(1 2) (list x y)) \
                   (error () :rejected)) \
                 ran))",
        "(:REJECTED NIL)",
    )])
}

#[test]
fn malformed_aux_specs_signal_an_error() -> TestResult {
    assert_forms(&[
        (
            "(handler-case (eval '(destructuring-bind (&aux (x 1 2)) nil x)) (error () :rejected))",
            ":REJECTED",
        ),
        (
            "(handler-case (eval '(destructuring-bind (&aux x &key y) nil (list x y))) \
               (error () :rejected))",
            ":REJECTED",
        ),
        (
            "(handler-case (eval '(destructuring-bind (&aux . x) nil x)) (error () :rejected))",
            ":REJECTED",
        ),
    ])
}

#[test]
fn deftype_keeps_aux_init_forms_unchanged() -> TestResult {
    assert_forms(&[
        (
            "(progn \
               (eval '(deftype aux-optional-probe \
                        (&aux (x ((lambda (&optional a) (if a 'integer 'string))))) x)) \
               (eval '(typep \"s\" 'aux-optional-probe)))",
            "T",
        ),
        (
            "(progn \
               (eval '(deftype aux-quoted-probe (&aux (x '(string &optional integer))) \
                        (if (equal x '(string &optional integer)) t nil))) \
               (eval '(typep 1 'aux-quoted-probe)))",
            "T",
        ),
        (
            "(progn \
               (eval '(deftype aux-default-probe \
                        ((head &optional second) &optional (third) \
                         &aux (all (list head second third))) \
                        (if (equal all '(1 * *)) t nil))) \
               (eval '(typep 0 '(aux-default-probe (1)))))",
            "T",
        ),
    ])
}
