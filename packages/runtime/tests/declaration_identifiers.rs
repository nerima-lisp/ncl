//! `DECLARATION` proclamations, and warnings about unrecognized declarations.

use ncl_runtime::Runtime;

fn assert_form(source: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{source}");
}

/// Count the warnings that evaluating `form` signals after `setup`.
fn assert_warnings(setup: &str, form: &str, expected: &str) {
    assert_form(
        &format!(
            "(let ((count 0)) (eval '(progn {setup})) (handler-bind ((warning (lambda (c) (incf count) (muffle-warning c)))) (eval '{form})) count)"
        ),
        expected,
    );
}

#[test]
fn an_unrecognized_declaration_signals_one_warning() {
    for form in [
        "(let () (declare (di-unknown)) nil)",
        "(let ((x 1)) (declare (di-unknown x)) x)",
        "(lambda (x) (declare (di-unknown x)) x)",
        "(locally (declare (di-unknown)) nil)",
    ] {
        assert_warnings("nil", form, "1");
    }
}

#[test]
fn a_handler_of_the_warning_may_transfer_control() {
    assert_form(
        "(block done (handler-bind ((warning (lambda (c) (return-from done :left)))) (eval '(let () (declare (di-unknown)) nil))))",
        ":LEFT",
    );
}

#[test]
fn an_unhandled_warning_does_not_stop_the_evaluation() {
    assert_form("(let ((x 1)) (declare (di-unknown x)) x)", "1");
}

#[test]
fn a_recognized_declaration_signals_no_warning() {
    for (setup, form) in [
        ("nil", "(let ((x 1)) (declare (fixnum x)) x)"),
        ("nil", "(let ((x 1)) (declare (bit x)) x)"),
        ("nil", "(let ((x 1)) (declare (unsigned-byte x)) x)"),
        (
            "nil",
            "(let ((x 1)) (declare (type integer x) (ignorable x) (optimize speed)) x)",
        ),
        (
            "(deftype di-type () 'integer)",
            "(let ((x 1)) (declare (di-type x)) x)",
        ),
        (
            "(defclass di-class () ())",
            "(let ((x (make-instance 'di-class))) (declare (di-class x)) x)",
        ),
        (
            "(defstruct di-structure a)",
            "(let ((x (make-di-structure))) (declare (di-structure x)) x)",
        ),
        (
            "(define-condition di-condition () ())",
            "(let ((x (make-condition 'di-condition))) (declare (di-condition x)) x)",
        ),
        (
            "(proclaim '(declaration di-name))",
            "(let ((x 1)) (declare (di-name x)) x)",
        ),
        (
            "(declaim (declaration di-name))",
            "(let ((x 1)) (declare (di-name x)) x)",
        ),
        ("nil", "(let ((x 1)) (declare (values fixnum)) x)"),
        (
            "(declaim (declaration values))",
            "(let ((x 1)) (declare (values fixnum)) x)",
        ),
    ] {
        assert_warnings(setup, form, "0");
    }
}

const DEFINITIONS: [&str; 4] = [
    "(deftype ,name () t)",
    "(defstruct ,name a b c)",
    "(defclass ,name () (a b c))",
    "(define-condition ,name (condition) (a b c))",
];

#[test]
fn a_declaration_name_cannot_name_a_type() {
    for name in ["(gensym)", "'di-name"] {
        for definition in DEFINITIONS {
            assert_form(
                &format!(
                    "(let ((name {name})) (proclaim `(declaration ,name)) (handler-case (progn (eval `{definition}) :defined) (error () :error)))"
                ),
                ":ERROR",
            );
        }
    }
}

#[test]
fn a_type_name_cannot_name_a_declaration() {
    // `EVAL` copies an uninterned symbol, so `DEFTYPE` would define the copy.
    let [_, uninterned @ ..] = DEFINITIONS;
    for (name, definitions) in [
        ("(gensym)", uninterned.as_slice()),
        ("'di-name", DEFINITIONS.as_slice()),
    ] {
        for definition in definitions {
            assert_form(
                &format!(
                    "(let ((name {name})) (eval `{definition}) (handler-case (progn (proclaim `(declaration ,name)) :proclaimed) (error () :error)))"
                ),
                ":ERROR",
            );
        }
    }
    assert_form(
        "(handler-case (proclaim '(declaration integer)) (error () :error))",
        ":ERROR",
    );
}

#[test]
fn a_declaration_name_may_be_proclaimed_twice() {
    assert_form(
        "(progn (proclaim '(declaration di-a di-b)) (proclaim '(declaration di-b di-a)))",
        "NIL",
    );
}

#[test]
fn an_uninterned_symbol_that_names_no_class_finds_none() {
    assert_form("(find-class (make-symbol \"NO-SUCH-CLASS\") nil)", "NIL");
}

#[test]
fn a_structure_may_have_an_uninterned_name() {
    assert_form(
        "(let ((name (gensym \"DI\"))) (eval `(defstruct ,name a)) (let ((object (funcall (intern (format nil \"MAKE-~A\" name)) :a 7))) (list (typep object name) (funcall (intern (format nil \"~A-A\" name)) object))))",
        "(T 7)",
    );
}

#[test]
fn a_rejected_proclamation_records_no_name() {
    assert_form(
        "(progn (handler-case (proclaim '(declaration di-early integer)) (error () nil)) (deftype di-early () 'integer) (typep 1 'di-early))",
        "T",
    );
}

fn assert_errors(forms: &[&str]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in forms {
        let source = format!("(handler-case (progn (eval '{form}) :accepted) (error () :error))");
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
        assert_eq!(runtime.format_result(value), ":ERROR", "{form}");
    }
}

#[test]
fn a_malformed_proclamation_is_an_error() {
    assert_errors(&[
        "(proclaim 1)",
        "(proclaim nil)",
        "(proclaim '(1))",
        "(proclaim '(special 1))",
        "(proclaim '(special . 1))",
        "(proclaim '(declaration 1))",
    ]);
}

#[test]
fn a_malformed_property_list_is_reported() {
    let forms = ["5", "(a . 5)"].map(|plist| {
        [
            "(proclaim '(declaration di-plist))",
            "(deftype di-plist () t)",
            "(defclass di-plist () ())",
            "(let ((x 1)) (declare (type di-plist x)) x)",
        ]
        .map(|form| format!("(progn (setf (symbol-plist 'di-plist) '{plist}) (eval '{form}))"))
    });
    for forms in &forms {
        assert_errors(&forms.each_ref().map(String::as_str));
    }
}

#[test]
fn a_malformed_type_definition_is_an_error() {
    assert_errors(&[
        "(deftype)",
        "(deftype di-t)",
        "(deftype 1 ())",
        "(deftype di-t 1)",
        "(deftype di-t (a . 1) t)",
        "(defclass)",
        "(defclass 1 () ())",
        "(defclass di-c 1 ())",
        "(defclass di-c (1) ())",
        "(defclass di-c () 1)",
        "(defclass di-c () (1))",
        "(defclass di-c () ((1)))",
        "(defclass di-c () ((x :initarg)))",
        "(defclass di-c () ((x 1 2)))",
        "(defclass di-c () (x) ())",
        "(defclass di-c () (x) 1)",
        "(defclass di-c () (x) (1 2))",
        "(defclass di-c () (x) (:default-initargs :a))",
        "(defclass di-c () (x) (:default-initargs . 1))",
        "(define-condition)",
        "(define-condition 1 () ())",
        "(define-condition di-e 1 ())",
        "(define-condition di-e () 1)",
        "(define-condition di-e () (1))",
        "(define-condition di-e () () 1)",
        "(defstruct)",
        "(defstruct 1)",
        "(defstruct di-s 1)",
        "(defstruct di-s (1))",
        "(defstruct di-s (a 1 1 1))",
        "(defstruct (di-s 1))",
        "(defstruct (di-s (:include di-none)))",
        "(defstruct (di-s (:include 1)))",
        "(defstruct (di-s (:constructor make-it (1))) a)",
        "(defstruct (di-s (:constructor make-it 1)) a)",
    ]);
}

#[test]
fn a_structure_whose_package_has_no_name_is_an_error() {
    assert_errors(&[
        "(let ((*package* nil)) (macroexpand-1 (list 'defstruct (make-symbol \"DI-S\") 'a)))",
        "(let ((name (intern \"X\" (make-package \"DI-GONE-1\" :use nil)))) (delete-package \"DI-GONE-1\") (eval `(defstruct ,name a)))",
        "(let ((name (intern \"X\" (make-package \"DI-GONE-2\" :use nil)))) (delete-package \"DI-GONE-2\") (eval `(defstruct (di-s (:include ,name)) a)))",
    ]);
}

#[test]
fn a_boa_constructor_takes_a_keyword_that_differs_from_its_slot() {
    assert_form(
        "(progn (defstruct (di-boa (:constructor di-boa (&key ((:k a) 5)))) a) (list (di-boa-a (di-boa :k 7)) (di-boa-a (di-boa))))",
        "(7 5)",
    );
}
