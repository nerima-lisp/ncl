//! End-to-end tests for condition slots, designators and handler types.

use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in cases {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

#[test]
fn slots_are_inherited_and_identified_by_name() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn \
               (define-condition base () ((a :initarg :a :initform 'x :reader base-a))) \
               (define-condition left (base) ((b :initarg :b :initform 'y :reader left-b))) \
               (define-condition right () ((c :initarg :c :initarg :cc :reader right-c))) \
               (define-condition both (left right) () (:default-initargs :a 'z)) \
               (let ((x (make-condition 'both :cc 1 :c 2))) \
                 (list (base-a x) (left-b x) (right-c x))))",
            "(Z Y 1)",
        ),
        (
            "(progn \
               (define-condition bad-datum (type-error) ((extra :initarg :extra :reader extra))) \
               (let ((x (make-condition 'bad-datum :datum 1 :expected-type 'symbol :extra 2))) \
                 (list (type-error-datum x) (type-error-expected-type x) (extra x))))",
            "(1 SYMBOL 2)",
        ),
        (
            "(progn \
               (define-condition my-unbound (unbound-slot) ()) \
               (let ((x (make-condition 'my-unbound :name 's :instance 7))) \
                 (list (cell-error-name x) (unbound-slot-instance x))))",
            "(S 7)",
        ),
    ])
}

#[test]
fn condition_designators_accept_classes_and_format_functions()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(typep (make-condition (find-class 'simple-error)) 'simple-error)",
            "T",
        ),
        (
            "(handler-case (error (formatter \"x\")) (simple-error () :simple))",
            ":SIMPLE",
        ),
        (
            "(handler-case (error 7) (type-error (c) (type-error-datum c)))",
            "7",
        ),
        (
            "(handler-case (warn 'error) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "(handler-case (warn (make-condition 'warning) 1) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "(not (string= (with-output-to-string (*error-output*) (warn \"w\")) \"\"))",
            "T",
        ),
    ])
}

#[test]
fn handlers_take_type_specifiers_class_objects_and_symbol_functions()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (error \"e\") ((or type-error simple-error) () :or))",
            ":OR",
        ),
        (
            "(handler-case (handler-case (error \"e\") (nil () :none)) (error () :outer))",
            ":OUTER",
        ),
        (
            "(block b (handler-bind ((#.(find-class 'error) (lambda (c) (return-from b :class)))) \
               (error \"e\")))",
            ":CLASS",
        ),
        (
            "(progn (defun throwing-handler (c) (declare (ignore c)) (throw 'done :symbol)) \
               (catch 'done (handler-bind ((error 'throwing-handler)) (error \"e\"))))",
            ":SYMBOL",
        ),
    ])
}

#[test]
fn classes_may_share_a_reader_over_differently_named_slots()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = ncl_runtime::Runtime::new()?;
    let value = runtime.eval(
        "(progn (define-condition first-shared (error) ((a :initarg :a :reader shared))) \
                (define-condition second-shared (error) ((b :initarg :b :reader shared))) \
                (list (shared (make-condition 'first-shared :a 1)) \
                      (shared (make-condition 'second-shared :b 2))))",
    )?;
    assert_eq!(runtime.format_result(value), "(1 2)");
    Ok(())
}
