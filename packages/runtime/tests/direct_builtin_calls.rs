//! A call compiled to a direct native entry answers as `FUNCALL` of the same
//! function does, including the condition it signals.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_runtime::Runtime;

const BINARY: [&str; 15] = [
    "=", "/=", ">", ">=", "<=", "logand", "logior", "logxor", "rem", "mod", "eq", "eql", "<", "+",
    "-",
];

const UNARY: [&str; 9] = [
    "zerop", "plusp", "minusp", "oddp", "evenp", "null", "not", "atom", "consp",
];

/// Fixnums at both ends, every other numeric type, and non-numbers.
const VALUES: &str = "(list 0 1 -1 7 -2 most-positive-fixnum most-negative-fixnum
    (expt 2 80) (- (expt 2 80)) 1.5 -0.0 1/2 #c(1 2) 'a \"s\" #\\a nil t (cons 1 2))";

const OUTCOME: &str = "(defun direct-outcome (thunk)
    (handler-case (multiple-value-list (funcall thunk))
      (type-error (c)
        (list 'type-error (type-error-datum c) (type-error-expected-type c)))
      (error (c) (list 'error (type-of c)))))";

fn runtime() -> Runtime {
    let mut runtime = Runtime::new().expect("runtime");
    runtime.eval(OUTCOME).expect("outcome helper");
    runtime
}

fn evaluate(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime.eval(source).expect(source);
    runtime.format_result(value)
}

#[test]
fn binary_calls_match_funcall() {
    let mut runtime = runtime();
    for name in BINARY {
        let source = format!(
            "(let ((bad '()))
               (dolist (a {VALUES} bad)
                 (dolist (b {VALUES})
                   (let ((x (direct-outcome (lambda () ({name} a b))))
                         (y (direct-outcome (lambda () (funcall #'{name} a b)))))
                     (unless (equal x y) (push (list a b x y) bad))))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn unary_calls_match_funcall() {
    let mut runtime = runtime();
    for name in UNARY {
        let source = format!(
            "(let ((bad '()))
               (dolist (a {VALUES} bad)
                 (let ((x (direct-outcome (lambda () ({name} a))))
                       (y (direct-outcome (lambda () (funcall #'{name} a)))))
                   (unless (equal x y) (push (list a x y) bad)))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn cons_stores_match_funcall() {
    let mut runtime = runtime();
    for name in ["rplaca", "rplacd"] {
        let source = format!(
            "(let ((bad '()))
               (dolist (target (list (cons 1 2) nil 3 \"s\") bad)
                 (let* ((a (if (consp target) (cons 1 2) target))
                        (b (if (consp target) (cons 1 2) target))
                        (x (direct-outcome (lambda () ({name} a (list 9)))))
                        (y (direct-outcome (lambda () (funcall #'{name} b (list 9))))))
                   (unless (equal x y) (push (list target x y) bad)))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn a_direct_call_returns_one_value_after_a_multiple_value_argument() {
    let mut runtime = runtime();
    for form in [
        "(= 3 (floor 7 2))",
        "(eq (floor 7 2) 3)",
        "(zerop (floor 7 2))",
        "(+ 1 (floor 7 2))",
        "(cons 1 (floor 7 2))",
        "(car (list (floor 7 2)))",
        "(null (values nil t))",
        "(not (values nil t))",
    ] {
        let source = format!("(length (multiple-value-list {form}))");
        assert_eq!(evaluate(&mut runtime, &source), "1", "eval {form}");
        let source = format!("(length (multiple-value-list (funcall (lambda () {form}))))");
        assert_eq!(evaluate(&mut runtime, &source), "1", "compiled {form}");
    }
}

#[test]
fn local_and_shadowing_functions_are_not_replaced() {
    let mut runtime = runtime();
    assert_eq!(
        evaluate(&mut runtime, "(flet ((null (x) (list 7 x))) (null 1))"),
        "(7 1)"
    );
    assert_eq!(
        evaluate(&mut runtime, "(flet ((+ (a b) (list a b))) (+ 1 2))"),
        "(1 2)"
    );
    for source in [
        "(defpackage :direct-shadow (:use :common-lisp) (:shadow \"EQ\"))",
        "(defun direct-shadow::eq (a b) (list a b))",
    ] {
        runtime.eval(source).expect(source);
    }
    assert_eq!(evaluate(&mut runtime, "(direct-shadow::eq 1 2)"), "(1 2)");
}

#[test]
fn a_store_through_a_direct_entry_survives_a_collection() {
    let mut runtime = runtime();
    runtime.set_strict_forwarding(true);
    runtime
        .eval("(defun direct-store (cell) (rplaca cell (list 1 2)) (rplacd cell (list 3)) cell)")
        .expect("define");
    runtime.set_gc_stress(true);
    assert_eq!(
        evaluate(&mut runtime, "(direct-store (cons nil nil))"),
        "((1 2) 3)"
    );
}
