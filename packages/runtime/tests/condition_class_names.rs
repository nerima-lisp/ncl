//! The name of a DEFINE-CONDITION class and the operators that read it.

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
fn class_name_returns_the_symbol_that_named_the_condition() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(define-condition named () ())) \
               (eq (class-name (find-class 'named)) 'named))",
            "T",
        ),
        (
            "(progn (eval '(define-condition named () ())) \
               (eq (class-name (class-of (make-condition 'named))) 'named))",
            "T",
        ),
    ])
}

#[test]
fn reports_and_handlers_find_the_class_by_its_name() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(define-condition named () ())) \
               (princ-to-string (make-condition 'named)))",
            "\"NAMED condition\"",
        ),
        (
            "(princ-to-string (make-condition 'type-error :datum 1 :expected-type 'list))",
            "\"The value 1 is not of type LIST.\"",
        ),
        (
            "(progn (eval '(define-condition named (warning) ())) \
               (signal (make-condition 'named)))",
            "NIL",
        ),
        (
            "(progn (eval '(define-condition named (error) ())) \
               (eval '(define-condition inner (named) ())) \
               (handler-case (error 'inner) (named (c) (class-name (class-of c)))))",
            "INNER",
        ),
    ])
}

#[test]
fn a_condition_class_object_is_a_type_specifier() -> TestResult {
    assert_forms(&[
        (
            "(progn (eval '(define-condition named () ())) \
               (list (typep (make-condition 'named) (find-class 'named)) \
                     (typep 1 (find-class 'named)) \
                     (typep (find-class 'named) 'class)))",
            "(T NIL T)",
        ),
        (
            "(progn (eval '(define-condition |named| () ())) \
               (typep (make-condition '|named|) (find-class '|named|)))",
            "T",
        ),
    ])
}

#[test]
fn an_instance_of_an_ordinary_class_has_no_condition_report() -> TestResult {
    assert_forms(&[(
        "(progn (eval '(defclass ordinary () ())) \
           (search \"condition\" (princ-to-string (make-instance 'ordinary))))",
        "NIL",
    )])
}
