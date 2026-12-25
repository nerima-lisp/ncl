//! CLHS TYPEP: `values`, and a list headed by `values` or `function`, are
//! errors as the type specifier.

use ncl_runtime::Runtime;

#[test]
fn typep_signals_for_specifiers_that_only_declare() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn (deftype only-declares () '(values integer))
                    (deftype declares-function () '(function (t) t)))",
            "DECLARES-FUNCTION",
        ),
        (
            "(mapcar (lambda (type)
                       (handler-case (typep 'a type)
                         (type-error (c) (equal (type-error-datum c) type))))
                     '(values (values) (values t t t t) (function) (function () t)))",
            "(T T T T T)",
        ),
        (
            "(mapcar (lambda (type) (handler-case (typep 'a type) (type-error () :error)))
                     '(only-declares declares-function (and symbol (values))
                       (or integer (function () t)) (not (values t))))",
            "(:ERROR :ERROR :ERROR :ERROR :ERROR)",
        ),
        (
            "(mapcar (lambda (object) (typep object 'function)) (list #'car (lambda () 1) 'car))",
            "(T T NIL)",
        ),
        (
            "(list (typep 'a '(or symbol (values))) (typep 1 '(and symbol (values))))",
            "(T NIL)",
        ),
        ("(funcall (coerce 'car '(function (t) t)) '(1))", "1"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
