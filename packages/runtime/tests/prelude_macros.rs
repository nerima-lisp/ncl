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

#[test]
fn inner_bindings_shadow_slot_names() {
    let prologue = "(defclass test-cell () ((x :initform 1)))";
    for (body, expected) in [
        ("(progn (let ((x 7)) (setq x 5)) (slot-value p 'x))", "1"),
        (
            "(list (loop for x in '(2 3) collect x) (slot-value p 'x))",
            "((2 3) 1)",
        ),
        ("(mapcar (lambda (x) (* x x)) '(2 3))", "(4 9)"),
        ("((lambda (x &optional (y x)) y) 7)", "7"),
        (
            "(progn ((lambda (x &aux (y (setq x 5))) y) 7) (slot-value p 'x))",
            "1",
        ),
        ("(flet ((f (&key (x 7) (y x)) y)) (f))", "7"),
        ("((lambda (&rest x &aux (y (car x))) y) 7)", "7"),
        ("((lambda (&optional (x x)) x))", "1"),
    ] {
        let source = format!(
            "(progn {prologue}
                    (let ((p (make-instance 'test-cell)))
                      (with-slots (x) p {body})))"
        );
        assert_results(&[(&source, expected)]);
    }
}

#[test]
fn symbol_macro_places_evaluate_each_subform_once() {
    assert_results(&[
        (
            "(let ((i 0) (v (vector 10 20 30)))
               (symbol-macrolet ((x (aref v (incf i))))
                 (incf x)
                 (list i (aref v 0) (aref v 1) (aref v 2))))",
            "(1 10 21 30)",
        ),
        (
            "(let ((i 0) (v (vector 0 0 0)))
               (symbol-macrolet ((x (aref v (incf i))))
                 (setf x (incf i))
                 (list (aref v 0) (aref v 1) (aref v 2))))",
            "(0 2 0)",
        ),
        (
            "(let ((c (list 1 2)))
               (symbol-macrolet ((x (car c)) (y (cdr c)))
                 (push 0 y)
                 (decf x)
                 (list (pop y) c)))",
            "(0 (0 2))",
        ),
        (
            "(let ((i 0) (v (vector 10 20 30)))
               (symbol-macrolet ((x (aref v (incf i))))
                 (incf (the fixnum x))
                 (list i (aref v 0) (aref v 1) (aref v 2))))",
            "(1 10 21 30)",
        ),
        (
            "(let ((i 0) (v (vector nil nil nil)))
               (symbol-macrolet ((x (aref v (incf i))))
                 (symbol-macrolet ((y (the list x)))
                   (push i (the t y))
                   (list i (aref v 0) (aref v 1) (aref v 2)))))",
            "(1 NIL (0) NIL)",
        ),
        (
            "(let ((c (list 1 2)))
               (symbol-macrolet ((x (car c)))
                 (symbol-macrolet ((y x))
                   (setq y 3)
                   (psetq x 4)
                   (multiple-value-setq (y) 5)
                   c)))",
            "(5 2)",
        ),
    ]);
}

#[test]
fn an_expansion_that_assigns_itself_again_is_rejected() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defmacro test-self-place () 'x)")
        .unwrap_or_else(|error| panic!("defmacro: {error}"));
    for source in [
        "(symbol-macrolet ((x (the t x))) (setq x 1))",
        "(symbol-macrolet ((x (the t x))) (incf (the t x)))",
        "(symbol-macrolet ((x (test-self-place))) (setq x 1))",
    ] {
        let Err(error) = runtime.eval(source) else {
            panic!("{source}: a cyclic place was assigned");
        };
        let report = error.to_string();
        assert!(
            report.contains("a symbol macro expansion cannot be assigned"),
            "{source}: {report}"
        );
    }
}
