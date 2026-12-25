//! Element access on arrays of every element type and of three dimensions
//! answers through its native entry as `FUNCALL` of the same function does.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

use ncl_runtime::Runtime;

const FIXTURES: [&str; 4] = [
    "(defun typed-outcome (thunk)
       (handler-case (multiple-value-list (funcall thunk))
         (type-error (c)
           (list 'type-error (type-error-datum c) (type-error-expected-type c)))
         (serious-condition (c) (list 'serious (type-of c)))))",
    "(defun typed-contents (a)
       (let ((all '()))
         (dotimes (i (array-total-size a) all)
           (push (row-major-aref a i) all))))",
    // An array of each element type, with an element of that type.
    "(defparameter *typed-elements*
       (list (list t 'x) (list 'fixnum 1) (list '(integer 0 1000) 1)
             (list '(unsigned-byte 8) 1) (list '(signed-byte 8) -1)
             (list 'integer 1) (list 'single-float 1.5) (list 'double-float 1.5d0)
             (list 'bit 1) (list 'character #\\a) (list 'base-char #\\a)))",
    // Integers at both ends of a fixnum, and every other kind of value.
    "(defparameter *typed-values*
       (list 0 1 2 -1 300 most-positive-fixnum most-negative-fixnum
             (expt 2 80) (- (expt 2 80)) 1.5 2.5d0 1/2 #\\b 'y nil \"s\" (list 1)))",
];

const DIMENSIONS: [&str; 3] = ["4", "'(2 2)", "'(2 1 2)"];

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
fn a_store_of_any_value_into_any_element_type_matches_funcall() {
    let mut runtime = runtime();
    for (dimensions, subscripts) in DIMENSIONS.iter().zip(["1", "1 1", "1 0 1"]) {
        let source = format!(
            "(let ((bad '()))
               (dolist (row *typed-elements* bad)
                 (dolist (v *typed-values*)
                   (flet ((fresh ()
                            (make-array {dimensions} :element-type (first row)
                                                     :initial-element (second row))))
                     (let* ((a (fresh))
                            (b (fresh))
                            (x (typed-outcome
                                 (lambda () (ncl-ext::aref-set a {subscripts} v))))
                            (y (typed-outcome
                                 (lambda ()
                                   (funcall #'ncl-ext::aref-set b {subscripts} v)))))
                       (unless (and (equal x y)
                                    (equal (typed-contents a) (typed-contents b)))
                         (push (list row v x y) bad)))))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{dimensions}");
    }
}

#[test]
fn a_rejected_element_signals_a_type_error_and_stores_nothing() {
    let mut runtime = runtime();
    for (dimensions, subscripts) in DIMENSIONS.iter().zip(["1", "1 1", "1 0 1"]) {
        for (element_type, value) in [
            ("(integer 0 1000)", "-1"),
            ("(integer 0 1000)", "1.5"),
            ("(signed-byte 8)", "#\\a"),
            ("fixnum", "'a"),
        ] {
            let source = format!(
                "(let ((a (make-array {dimensions} :element-type '{element_type}
                                                   :initial-element 7)))
                   (list (handler-case (setf (aref a {subscripts}) {value})
                           (type-error () :type-error))
                         (aref a {subscripts})))"
            );
            assert_eq!(
                evaluate(&mut runtime, &source),
                "(:TYPE-ERROR 7)",
                "{element_type} {value}"
            );
        }
    }
}

#[test]
fn three_subscripts_match_funcall() {
    let mut runtime = runtime();
    runtime
        .eval(
            "(defun typed-cubes ()
               (list (make-array '(2 3 2) :initial-element 0)
                     (make-array '(2 3 2) :element-type '(integer 0 1000) :initial-element 0)
                     (make-array '(2 3 2) :adjustable t :initial-element 0)
                     (make-array '(2 3 2) :displaced-to (make-array 12 :initial-element 0))
                     (make-array '(2 3) :initial-element 0)
                     (make-array '(0 3 2))
                     (vector 1 2 3) \"abc\" 5 nil))",
        )
        .expect("cubes");
    for (name, value) in [("aref", ""), ("ncl-ext::aref-set", "9")] {
        let source = format!(
            "(let ((bad '())
                   (subscripts (list -1 0 1 3 1.5 'a (expt 2 20))))
               (dotimes (n (length (typed-cubes)) bad)
                 (dolist (i subscripts)
                   (dolist (j subscripts)
                     (dolist (k subscripts)
                       (let* ((a (nth n (typed-cubes)))
                              (b (nth n (typed-cubes)))
                              (x (typed-outcome (lambda () ({name} a i j k {value}))))
                              (y (typed-outcome
                                   (lambda () (funcall #'{name} b i j k {value})))))
                         (unless (and (equal (subst :array a x) (subst :array b y))
                                      (or (not (arrayp a))
                                          (equal (typed-contents a) (typed-contents b))))
                           (push (list n i j k x y) bad))))))))"
        );
        assert_eq!(evaluate(&mut runtime, &source), "NIL", "{name}");
    }
}

#[test]
fn a_store_through_three_subscripts_returns_one_value_and_evaluates_in_order() {
    let mut runtime = runtime();
    assert_eq!(
        evaluate(
            &mut runtime,
            "(let ((a (make-array '(2 2 2) :initial-element 0)) (order '()))
               (flet ((note (tag value) (push tag order) value))
                 (list (multiple-value-list
                         (setf (aref (note :array a) (note :i 1) (note :j 0) (note :k 1))
                               (note :value (floor 7 2))))
                       (reverse order)
                       (typed-contents a))))"
        ),
        "((3) (:ARRAY :I :J :K :VALUE) (0 0 3 0 0 0 0 0))"
    );
}

#[test]
fn a_subscript_too_large_to_pack_still_reaches_its_element() {
    let mut runtime = runtime();
    assert_eq!(
        evaluate(
            &mut runtime,
            "(let* ((last (expt 2 20))
                    (a (make-array (list 1 1 (1+ last)) :initial-element 0)))
               (list (setf (aref a 0 0 last) 5)
                     (aref a 0 0 last)
                     (row-major-aref a last)))"
        ),
        "(5 5 5)"
    );
}

#[test]
fn stores_into_typed_arrays_survive_gc_stress() {
    let mut runtime = runtime();
    runtime.set_strict_forwarding(true);
    runtime
        .eval(
            "(defun typed-fill (big)
               (let ((cube (make-array '(2 2 2)))
                     (integers (make-array '(2 2) :element-type 'integer :initial-element 0))
                     (floats (make-array 2 :element-type 'double-float :initial-element 0d0)))
                 (setf (aref cube 1 0 1) (list 1 2)
                       (aref cube 0 1 0) (list 3)
                       (aref integers 1 1) (* big 3)
                       (aref floats 1) (+ 0.25d0 0.5d0))
                 (list (aref cube 1 0 1) (aref cube 0 1 0)
                       (= (aref integers 1 1) (* 3 (expt 2 80)))
                       (= (aref floats 1) 0.75d0)
                       (handler-case (setf (aref cube 0 'a 0) (list 4))
                         (type-error (c) (type-error-datum c)))
                       (handler-case (setf (aref integers 0 0) (list 5))
                         (type-error () :rejected)))))",
        )
        .expect("define");
    runtime.set_gc_stress(true);
    assert_eq!(
        evaluate(&mut runtime, "(typed-fill (expt 2 80))"),
        "((1 2) (3) T T A :REJECTED)"
    );
}
