//! `catch` delivers every value of the `throw` that reaches it.

use ncl_runtime::Runtime;

fn assert_evaluates(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn catch_returns_every_thrown_value() {
    assert_evaluates(&[
        (
            "(multiple-value-list (catch 'a (throw 'a (values 1 2 3))))",
            "(1 2 3)",
        ),
        (
            "(multiple-value-list (catch 'a (throw 'a (values))))",
            "NIL",
        ),
        (
            "(multiple-value-list (catch 'a (unwind-protect (throw 'a (values 1 2 3)) (values 4 5))))",
            "(1 2 3)",
        ),
        (
            "(multiple-value-list (catch 'a (unwind-protect (throw 'a (values)) (values 4 5))))",
            "NIL",
        ),
        ("(multiple-value-list (catch 'a (values 1 2 3)))", "(1 2 3)"),
    ]);
}

#[test]
fn thrown_values_cross_special_bindings() {
    assert_evaluates(&[
        (
            "(progn (defvar *thrown* 0) (defun thrower (*thrown*) (throw 'a (values *thrown* 2 3))) 1)",
            "1",
        ),
        (
            "(list (multiple-value-list (catch 'a (thrower 1))) *thrown*)",
            "((1 2 3) 0)",
        ),
        (
            "(list (multiple-value-list (catch 'a (let ((*thrown* 4)) (unwind-protect (thrower 5) (values 6 7))))) *thrown*)",
            "((5 2 3) 0)",
        ),
        (
            "(list (multiple-value-list (catch 'a (let ((*thrown* 4)) (declare (special *thrown*)) (throw 'a (values))))) *thrown*)",
            "(NIL 0)",
        ),
    ]);
}

#[test]
fn a_single_thrown_object_is_delivered_as_it_is() {
    assert_evaluates(&[
        (
            "(multiple-value-list (catch 'a (throw 'a (cons 1 2))))",
            "((1 . 2))",
        ),
        ("(multiple-value-list (catch 'a (throw 'a 1)))", "(1)"),
        (
            "(multiple-value-list (catch 'a (catch 'b (throw 'a (values 1 2)))))",
            "(1 2)",
        ),
    ]);
}
