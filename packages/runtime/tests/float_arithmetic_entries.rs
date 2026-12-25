//! `+`, `-` and `*` of floats answer through their native entries as `FUNCALL`
//! of the same function does, bit for bit and condition for condition.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_runtime::Runtime;

const FIXTURES: [&str; 3] = [
    "(defun float-outcome (thunk)
       (handler-case (multiple-value-list (funcall thunk))
         (type-error (c)
           (list 'type-error (type-error-datum c) (type-error-expected-type c)))
         (serious-condition (c) (list 'serious (type-of c)))))",
    // Repeated squaring leaves the finite range without a literal for infinity.
    "(defparameter *infinity*
       (let ((x 1d300)) (funcall #'* x x)))",
    // Both formats, both zeros, the ends of the range, infinities, NaN, and
    // every other kind of operand.
    "(defparameter *float-operands*
       (list 0.0 -0.0 0d0 -0d0 1.0 1d0 -1.5 0.1 0.1d0 3.4e38 1.7d308 -1.7d308
             5d-324 -5d-324 1d-200 *infinity* (funcall #'- *infinity*)
             (funcall #'- *infinity* *infinity*)
             0 1 -3 most-positive-fixnum most-negative-fixnum
             (expt 2 80) 1/3 #c(1 2) #c(1.5 -0.0)
             'a \"s\" #\\a nil (list 1.5) (vector 1.5)))",
];

fn runtime() -> Runtime {
    let mut runtime = Runtime::new().expect("runtime");
    for source in FIXTURES {
        runtime.eval(source).expect(source);
    }
    runtime
}

fn evaluate(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime.eval(source).expect(source);
    runtime.format_result(value)
}

#[test]
fn every_pair_of_operands_matches_funcall() {
    let mut runtime = runtime();
    for name in ["+", "-", "*"] {
        // EQL tells floats apart by their bits, so -0.0 is not 0.0 here.
        let source = format!(
            "(let ((bad '()))
               (dolist (a *float-operands* bad)
                 (dolist (b *float-operands*)
                   (let ((x (float-outcome (lambda () ({name} a b))))
                         (y (float-outcome (lambda () (funcall #'{name} a b)))))
                     (unless (equal x y) (push (list a b x y) bad))))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn signed_zeros_and_overflow_have_their_binary64_results() {
    let mut runtime = runtime();
    for (form, expected) in [
        ("(eql (+ -0.0 -0.0) 0.0)", "T"),
        ("(eql (- -0.0 0.0) -0.0)", "T"),
        ("(eql (* -1.0 0.0) -0.0)", "T"),
        ("(eql 0.0 -0.0)", "NIL"),
        ("(eql (+ 0.5 0.25d0) 0.75d0)", "T"),
        ("(eql (* 1.7d308 10d0) *infinity*)", "T"),
        ("(eql (+ 1.7d308 1.7d308) *infinity*)", "T"),
        ("(eql (- -1.7d308 1.7d308) (- *infinity*))", "T"),
        ("(> *infinity* 1.7d308)", "T"),
    ] {
        assert_eq!(evaluate(&mut runtime, form), expected, "{form}");
    }
}

#[test]
fn operands_that_are_not_numbers_signal_a_type_error() {
    let mut runtime = runtime();
    for name in ["+", "-", "*"] {
        for (operands, datum) in [("1.5 'a", "A"), ("'a 1.5", "A"), ("nil 2d0", "NIL")] {
            let source = format!(
                "(handler-case (let ((v (list {operands}))) ({name} (first v) (second v)))
                   (type-error (c) (list :rejected (type-error-datum c))))"
            );
            assert_eq!(
                evaluate(&mut runtime, &source),
                format!("(:REJECTED {datum})"),
                "{name} {operands}"
            );
        }
    }
}

#[test]
fn float_results_survive_gc_stress() {
    let mut runtime = runtime();
    runtime.set_strict_forwarding(true);
    runtime
        .eval(
            "(defun float-fold (values)
               (let ((sum 0.0) (difference 0.0) (product 1.0) (kept '()))
                 (dolist (v values (list sum difference product (reverse kept)))
                   (setq sum (+ sum v)
                         difference (- difference v)
                         product (* product v))
                   (push (+ (* v v) (- v 0.5)) kept))))",
        )
        .expect("define");
    runtime.set_gc_stress(true);
    assert_eq!(
        evaluate(
            &mut runtime,
            "(equal (float-fold (list 1.5 2.0d0 -4.0 0.25))
                    '(-0.25 0.25 -3.0 (3.25 5.5 11.5 -0.1875)))"
        ),
        "T"
    );
}
