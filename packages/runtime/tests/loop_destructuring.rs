//! LOOP destructuring integration tests.
use ncl_runtime::Runtime;

#[test]
fn loop_destructuring_bindings() {
    let cases = [
        ("(loop for (q r) = (list 1 2) repeat 1 collect q)", "(1)"),
        (
            "(loop for (a b) = '(1 2) then (list b a) repeat 3 collect (list a b))",
            "((1 2) (2 1) (1 2))",
        ),
        (
            "(loop for (a . b) = '(1 . 2) repeat 1 collect (list a b))",
            "((1 2))",
        ),
        (
            "(loop with (a b) = '(1 2) repeat 1 collect (list a b))",
            "((1 2))",
        ),
        (
            "(loop for (a b) in '((1 2) (3 4)) collect (list a b))",
            "((1 2) (3 4))",
        ),
        ("(loop for (nil b) = '(1 2) repeat 1 collect b)", "(2)"),
        ("(loop for nil = 1 repeat 1 collect 42)", "(42)"),
        (
            "(loop for (a b) = '(1 2) then (list b a) and x = 3 then a repeat 3 collect (list a b x))",
            "((1 2 3) (2 1 1) (1 2 2))",
        ),
        (
            "(let ((n 0)) (loop for (a b) = (progn (incf n) (list n n)) repeat 2 collect (list a b n)))",
            "((1 1 1) (2 2 2))",
        ),
        ("(loop with (nil b) = '(1 2) repeat 1 collect b)", "(2)"),
        (
            "(loop for (a b) = '(1 2) then (list c d) and (c d) = '(3 4) then (list a b) repeat 2 collect (list a b c d))",
            "((1 2 3 4) (3 4 1 2))",
        ),
        (
            "(loop with (a b) = '(1 2) with c = (+ a b) repeat 1 collect c)",
            "(3)",
        ),
        (
            "(let ((a 9)) (loop with (a b) = '(1 2) and c = a repeat 1 collect (list a b c)))",
            "((1 2 9))",
        ),
        (
            "(loop for (a nil b) = '(1 2 3) do (return (list a b)))",
            "(1 3)",
        ),
        ("(loop for (x . y) = '(1 . 2) do (return y))", "2"),
        (
            "(loop for (a b) of-type integer in '((1 2) (3 4)) collect (+ a b))",
            "(3 7)",
        ),
        (
            "(loop for (a b) of-type (integer integer) = '(1 2) then (list b a) repeat 2 collect (list a b))",
            "((1 2) (2 1))",
        ),
        (
            "(loop with (a b) of-type integer = '(1 2) and (c d) of-type integer = '(3 4) and (e f) return (list a b c d e f))",
            "(1 2 3 4 NIL NIL)",
        ),
        (
            "(loop for (a b c) = '(1) repeat 1 collect (list a b c))",
            "((1 NIL NIL))",
        ),
        (
            "(loop for (a b) = '(1 2) then (list b a) for c = a repeat 2 collect (list a b c))",
            "((1 2 1) (2 1 2))",
        ),
        (
            "(loop for ((a . b) (c . d)) of-type ((integer . integer) (integer . integer)) in '(((1 . 2) (3 . 4))) collect (list a b c d))",
            "((1 2 3 4))",
        ),
        (
            "(loop with (a b) of-type integer return (list a b))",
            "(0 0)",
        ),
    ];
    for (form, expected) in cases {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}

#[test]
fn loop_rejects_malformed_destructuring_clauses() {
    for form in [
        "(loop for (x . 17) = nil collect x)",
        "(loop for (x (y . 17)) = nil collect x)",
        "(loop for (x y) =)",
        "(loop for (x y) = nil then)",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        assert!(runtime.eval(form).is_err(), "{form}");
    }
}

#[test]
fn with_initializers_run_before_for_equals_takes_its_first_value() {
    let cases = [
        (
            "(let ((x 100)) (loop for x = 1 with (a b) = (list x 2) repeat 1 collect (list x a b)))",
            "((1 NIL 2))",
        ),
        (
            "(let ((x 100)) (loop for x = 1 with y = x repeat 1 collect (list x y)))",
            "((1 NIL))",
        ),
        (
            "(loop for x = 1 with (a b) = (list x 2) repeat 1 collect (list a b))",
            "((NIL 2))",
        ),
        (
            "(let ((a 100)) (loop for (a b) = '(1 2) with (c d) = (list a b) repeat 1 collect (list a b c d)))",
            "((1 2 NIL NIL))",
        ),
        (
            "(let ((a 100)) (loop for (a b) = '(1 2) with c = a repeat 1 collect (list a b c)))",
            "((1 2 NIL))",
        ),
        (
            "(let ((a 9)) (loop for x = 1 with (a b) = (list x 2) and c = a repeat 1 collect (list a b c)))",
            "((NIL 2 9))",
        ),
        (
            "(let ((n 0)) (loop for x = (incf n) with y = (incf n) repeat 1 collect (list x y)))",
            "((2 1))",
        ),
        ("(loop with x = 3 for y from x repeat 1 collect y)", "(3)"),
        ("(loop for x from 3 with y = x repeat 1 collect y)", "(3)"),
    ];
    for (form, expected) in cases {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}
