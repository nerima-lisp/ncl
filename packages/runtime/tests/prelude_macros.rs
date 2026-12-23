//! Standard macros defined in the Lisp prelude.

use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn with_compilation_unit_runs_its_body() {
    assert_results(&[("(with-compilation-unit (:override t) 1 2)", "2")]);
}

#[test]
fn slot_and_accessor_names_read_and_write_through_the_instance() {
    assert_results(&[
        (
            "(progn (defclass test-point () ((x :initform 1 :accessor test-x) (y :initform 2)))
                    (let ((p (make-instance 'test-point)))
                      (with-slots (x (b y)) p
                        (setf x 10)
                        (setq b (+ b 1))
                        (+ (* 100 x) (* 10 b) (- (slot-value p 'x) (slot-value p 'y))))))",
            "1037",
        ),
        (
            "(let ((c (cons (cons 1 2) 3)))
               (with-accessors ((head car)) c
                 (setf head nil)
                 (push 5 head)
                 (car (car c))))",
            "5",
        ),
    ]);
}
