//! Integration coverage for `T` as a symbol, `satisfies` types,
//! `upgraded-complex-part-type`, and `slot-exists-p` on arbitrary objects.

use ncl_runtime::Runtime;

fn check(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn t_dispatches_as_a_symbol() {
    check(&[
        (
            "(progn (defgeneric sy (x))
                    (defmethod sy ((x symbol)) :sym)
                    (defmethod sy ((x t)) :other)
                    (list (sy t) (sy nil) (sy 'a) (sy 1)))",
            "(:SYM :SYM :SYM :OTHER)",
        ),
        ("(eq (class-of t) (find-class 'symbol))", "T"),
        (
            "(list (type-of t) (typep t 'symbol) (typep t 'boolean))",
            "(BOOLEAN T T)",
        ),
    ]);
}

#[test]
fn t_and_nil_are_the_symbols_common_lisp_holds() {
    check(&[
        (
            "(list (symbol-name t) (symbol-name nil))",
            "(\"T\" \"NIL\")",
        ),
        (
            "(list (package-name (symbol-package t)) (package-name (symbol-package nil)))",
            "(\"COMMON-LISP\" \"COMMON-LISP\")",
        ),
        (
            "(list (eq (intern \"T\" \"CL\") t) (eq (intern \"NIL\" \"CL\") nil) (eq (read-from-string \"t\") t))",
            "(T T T)",
        ),
        (
            "(multiple-value-list (find-symbol \"T\" \"CL-USER\"))",
            "(T :INHERITED)",
        ),
        ("(list (constantp 't) (constantp nil))", "(T T)"),
        (
            "(list (string= t \"A\") (string= t \"T\") (string= nil \"NIL\") (string t))",
            "(NIL T T \"T\")",
        ),
    ]);
}

#[test]
fn the_symbol_cells_of_t_and_nil_are_readable_and_constant() {
    check(&[
        ("(list (symbol-value t) (symbol-value nil))", "(T NIL)"),
        (
            "(let ((x t) (y nil)) (list (symbol-value x) (symbol-value y) (boundp x) (boundp y)))",
            "(T NIL T T)",
        ),
        (
            "(let ((x t)) (list (fboundp x) (symbol-plist x) (get x :a)))",
            "(NIL NIL NIL)",
        ),
        (
            "(let ((x t)) (handler-case (set x 1) (error () :error)))",
            ":ERROR",
        ),
        (
            "(let ((x t)) (handler-case (funcall x) (error () :error)))",
            ":ERROR",
        ),
        ("(symbol-name (copy-symbol t t))", "\"T\""),
        (
            "(progn (defpackage \"RTPB-IMPORT\" (:use))
                    (import '(t nil) \"RTPB-IMPORT\")
                    (list (eq (find-symbol \"T\" \"RTPB-IMPORT\") t)
                          (unintern 't \"RTPB-IMPORT\")
                          (find-symbol \"T\" \"RTPB-IMPORT\")))",
            "(T T NIL)",
        ),
        (
            "(handler-case (symbol-value 5) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]);
}

#[test]
fn satisfies_calls_the_named_predicate() {
    check(&[
        (
            "(list (typep 5 '(satisfies plusp)) (typep -5 '(satisfies plusp)))",
            "(T NIL)",
        ),
        (
            "(progn (defun rtpb-small (x) (< x 10))
                    (list (typep 5 '(and integer (satisfies rtpb-small)))
                          (typep 50 '(and integer (satisfies rtpb-small)))
                          (typep \"a\" '(or string (satisfies rtpb-small)))
                          (typep 5 '(not (satisfies rtpb-small)))))",
            "(T NIL T NIL)",
        ),
        (
            "(progn (deftype rtpb-even () '(satisfies evenp))
                    (list (typep 4 'rtpb-even) (typecase 3 (rtpb-even :even) (t :odd))))",
            "(T :ODD)",
        ),
        ("(progn (defpackage \"RTPB-PRED\" (:use \"CL\")) t)", "T"),
        (
            "(progn (defun rtpb-pred::yes (x) (declare (ignore x)) t)
                    (typep 1 '(satisfies rtpb-pred::yes)))",
            "T",
        ),
        (
            "(progn (defun rtpb-two (x) (values x :extra))
                    (multiple-value-list (typep 1 '(satisfies rtpb-two))))",
            "(T)",
        ),
        ("(coerce 4 '(and integer (satisfies evenp)))", "4"),
    ]);
}

#[test]
fn satisfies_keeps_its_object_across_a_collecting_predicate() {
    check(&[(
        "(progn (defun rtpb-churn (x)
                    (declare (ignore x))
                    (dotimes (i 20000) (make-string 1000))
                    t)
                (let ((object (cons (make-string 3 :initial-element #\\a) (list 1 2))))
                  (list (typep object '(and (satisfies rtpb-churn) (satisfies rtpb-churn) cons))
                        (typep object '(cons (and string (satisfies rtpb-churn))
                                             (and list (satisfies rtpb-churn))))
                        object)))",
        "(T T (\"aaa\" 1 2))",
    )]);
}

#[test]
fn satisfies_lets_the_predicate_signal_and_exit() {
    check(&[
        (
            "(progn (defun rtpb-fail (x) (error \"no ~a\" x))
                    (handler-case (typep 1 '(satisfies rtpb-fail)) (simple-error () :signaled)))",
            ":SIGNALED",
        ),
        (
            "(progn (defun rtpb-throw (x) (throw :out x))
                    (catch :out (typep 7 '(and integer (satisfies rtpb-throw))) :returned))",
            "7",
        ),
        (
            "(handler-case (typep 1 '(satisfies rtpb-undefined)) (error () :error))",
            ":ERROR",
        ),
        (
            "(list (handler-case (typep 5 '(satisfies t)) (error () :error))
                   (handler-case (typep 5 '(satisfies nil)) (error () :error))
                   (handler-case (typep 5 '(satisfies 7)) (error () :error))
                   (handler-case (typep (list 5) '(cons (satisfies 7))) (error () :error)))",
            "(:ERROR :ERROR :ERROR :ERROR)",
        ),
    ]);
}

#[test]
fn upgraded_complex_part_type_names_the_part_representation() {
    check(&[
        (
            "(list (upgraded-complex-part-type 'real)
                   (upgraded-complex-part-type 'fixnum)
                   (upgraded-complex-part-type '(integer 0 5))
                   (upgraded-complex-part-type 'single-float)
                   (upgraded-complex-part-type '(or ratio double-float))
                   (upgraded-complex-part-type nil))",
            "(REAL RATIONAL RATIONAL DOUBLE-FLOAT REAL NIL)",
        ),
        (
            "(handler-case (upgraded-complex-part-type 'string) (error () :error))",
            ":ERROR",
        ),
    ]);
}

#[test]
fn slot_exists_p_answers_for_any_object() {
    check(&[
        (
            "(list (slot-exists-p 'b :a) (slot-exists-p 1 'a) (slot-exists-p nil 'a) (slot-exists-p t 'a))",
            "(NIL NIL NIL NIL)",
        ),
        (
            "(progn (defstruct rtpb-s a)
                    (list (slot-exists-p (make-rtpb-s) 'a) (slot-exists-p (make-rtpb-s) 'b)))",
            "(T NIL)",
        ),
        (
            "(progn (defclass rtpb-c () ((x)))
                    (list (slot-exists-p (make-instance 'rtpb-c) 'x)
                          (slot-exists-p (make-instance 'rtpb-c) 'y)))",
            "(T NIL)",
        ),
    ]);
}

#[test]
fn compiled_references_to_t_and_nil_cells_signal_errors() {
    check(&[
        (
            "(list (handler-case (t) (error () :error))
                   (handler-case (nil) (error () :error))
                   (handler-case (funcall #'t) (error () :error))
                   (handler-case (defun t () 1) (error () :error))
                   (handler-case (fmakunbound 't) (error () :error)))",
            "(:ERROR :ERROR :ERROR :ERROR :ERROR)",
        ),
        ("(progn (setq nil 1) nil)", "NIL"),
        (
            "(list (flet ((t () 1)) (t)) (block t (return-from t 2)))",
            "(1 2)",
        ),
    ]);
}

#[test]
fn type_of_names_the_class_of_an_instance() {
    check(&[
        (
            "(list (type-of #p\"x\") (type-of (make-random-state))
                   (type-of (make-condition 'simple-error)))",
            "(PATHNAME RANDOM-STATE SIMPLE-ERROR)",
        ),
        (
            "(progn (define-condition ncl-type-of-condition (error) ())
                    (let ((c (make-condition 'ncl-type-of-condition)))
                      (list (typep c (type-of c)) (eq (type-of c) (class-name (class-of c))))))",
            "(T T)",
        ),
    ]);
}

#[test]
fn coerce_to_the_type_or_class_of_an_object_returns_it() {
    check(&[
        (
            "(remove-if (lambda (x) (and (eq (coerce x (type-of x)) x)
                                         (eq (coerce x (class-of x)) x)))
                        (list #p\"x\" (make-random-state) (make-condition 'simple-error)
                              (make-hash-table) *package* (vector 1) 1 #\\a 'a))",
            "NIL",
        ),
        (
            "(handler-case (coerce 1 'random-state) (type-error () :bad))",
            ":BAD",
        ),
    ]);
}

#[test]
fn t_cannot_be_bound_or_assigned() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(setq t 1)",
        "(let ((t 1)) t)",
        "(let (t) t)",
        "((lambda (t) t) 1)",
        "((lambda (&optional t) t))",
        "((lambda (&key t) t))",
        "(symbol-macrolet ((t 1)) t)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn a_malformed_compound_specifier_matches_nothing() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(typep 1 '(not))",
        "(typep 1 '(not integer integer))",
        "(typep 1 '(and integer . 5))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), "NIL", "{source}");
    }
    assert!(runtime.eval("(function car cdr)").is_err());
}

#[test]
fn a_call_of_t_or_nil_names_that_symbol_in_the_condition() {
    check(&[
        (
            "(handler-case (t) (undefined-function (c) (eq (cell-error-name c) 't)))",
            "T",
        ),
        (
            "(handler-case (nil) (undefined-function (c) (eq (cell-error-name c) 'nil)))",
            "T",
        ),
        (
            "(handler-case (funcall #'t) (undefined-function (c) (eq (cell-error-name c) 't)))",
            "T",
        ),
        (
            "(handler-case (t) (undefined-function (c) (eq (eval (list 'quote (cell-error-name c))) 't)))",
            "T",
        ),
    ]);
}

#[test]
fn t_and_nil_work_as_keyword_names() {
    check(&[(
        "(funcall (lambda (&key ((t x) 0) ((nil y) 0)) (list x y)) 't 1 'nil 2)",
        "(1 2)",
    )]);
}
