//! `(eql form)` method specializers hold the value of `form` at definition time.
use ncl_runtime::Runtime;

fn runtime() -> Runtime {
    Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"))
}

fn check(runtime: &mut Runtime, source: &str, expected: &str) {
    let result = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(result), expected, "{source}");
}

#[test]
fn quoted_form_specializes_on_the_quoted_object() {
    check(
        &mut runtime(),
        "(progn (defgeneric eql-quoted (x)) \
                (defmethod eql-quoted ((x (eql 'bit))) 'bit) \
                (eql-quoted 'bit))",
        "BIT",
    );
}

#[test]
fn eql_specialized_fibonacci_preserves_numeric_results() {
    check(
        &mut runtime(),
        "(progn (defgeneric eql-fib-regression (x)) \
                (defmethod eql-fib-regression ((x (eql 0))) 1) \
                (defmethod eql-fib-regression ((x (eql 1))) 1) \
                (defmethod eql-fib-regression (x) \
                  (+ (eql-fib-regression (- x 1)) (eql-fib-regression (- x 2)))) \
                (list (eql-fib-regression 0) (eql-fib-regression 1) \
                      (eql-fib-regression 10)))",
        "(1 1 89)",
    );
}

#[test]
fn specializer_form_is_evaluated_once_per_definition() {
    let mut runtime = runtime();
    check(
        &mut runtime,
        "(progn (defparameter *eql-evaluations* 0) \
                (defgeneric eql-once (x)) \
                (defmethod eql-once ((x (eql (progn (incf *eql-evaluations*) 'a)))) :a) \
                (list (eql-once 'a) (eql-once 'a) \
                      (null (find-method #'eql-once nil (list '(eql a)))) \
                      *eql-evaluations*))",
        "(:A :A NIL 1)",
    );
    check(
        &mut runtime,
        "(progn (defgeneric eql-inline (x) \
                  (:method ((x (eql (incf *eql-evaluations*)))) :inline)) \
                (list (eql-inline 2) (eql-inline 2) *eql-evaluations*))",
        "(:INLINE :INLINE 2)",
    );
}

#[test]
fn specializer_form_sees_the_lexical_environment() {
    check(
        &mut runtime(),
        "(progn (defgeneric eql-lexical (x)) \
                (let ((key 'k)) (defmethod eql-lexical ((x (eql key))) :k)) \
                (eql-lexical 'k))",
        ":K",
    );
}

#[test]
fn equal_values_replace_the_method() {
    let mut runtime = runtime();
    check(
        &mut runtime,
        "(progn (defgeneric eql-replace (x)) \
                (defparameter *eql-old* (defmethod eql-replace ((x (eql (+ 1 2)))) :old)) \
                (defparameter *eql-new* (defmethod eql-replace ((x (eql 3))) :new)) \
                (list (eql-replace 3) \
                      (eq *eql-new* (find-method #'eql-replace nil (list '(eql 3)))) \
                      (eq *eql-old* *eql-new*) \
                      (find-method #'eql-replace nil (list (find-class 'integer)) nil)))",
        "(:NEW T NIL NIL)",
    );
}

#[test]
fn evaluated_specializers_survive_collection() {
    let mut runtime = runtime();
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    check(
        &mut runtime,
        "(progn (defparameter *eql-key* (list 1 2)) \
                (defgeneric eql-gc (x y)) \
                (defmethod eql-gc ((x (eql *eql-key*)) (y integer)) :old) \
                (defparameter *eql-gc-method* \
                  (defmethod eql-gc ((x (eql *eql-key*)) (y integer)) :new)) \
                (list (eql-gc *eql-key* 1) \
                      (eq *eql-gc-method* \
                          (find-method #'eql-gc nil \
                                       (list (list 'eql *eql-key*) (find-class 'integer)))) \
                      (find-method #'eql-gc nil \
                                   (list (list 'eql (list 1 2)) (find-class 'integer)) nil)))",
        "(:NEW T NIL)",
    );
}

#[test]
fn eql_and_class_methods_on_one_parameter_stay_distinct() {
    check(
        &mut runtime(),
        "(progn (defgeneric eql-mixed (x)) \
                (defmethod eql-mixed ((x integer)) :class) \
                (defmethod eql-mixed ((x (eql 1))) :eql) \
                (defmethod eql-mixed ((x integer)) :class-again) \
                (list (eql-mixed 1) (eql-mixed 2) \
                      (eq (find-method #'eql-mixed nil (list '(eql 1))) \
                          (find-method #'eql-mixed nil (list (find-class 'integer))))))",
        "(:EQL :CLASS-AGAIN NIL)",
    );
}

#[test]
fn malformed_eql_specializers_are_rejected() {
    let mut runtime = runtime();
    check(
        &mut runtime,
        "(progn (defgeneric eql-malformed (x)) \
                (defmethod eql-malformed ((x (eql 1))) :one) \
                t)",
        "T",
    );
    for source in [
        "(defmethod eql-malformed ((x (eql))) :none)",
        "(defmethod eql-malformed ((x (eql 1 2))) :two)",
        "(find-method #'eql-malformed nil (list '(eql)))",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
    check(&mut runtime, "(eql-malformed 1)", ":ONE");
}
