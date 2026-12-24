//! End-to-end tests for DEFSTRUCT constructors, accessors, and inheritance.

mod common;

use common::{assert_eval_with_stress_on, run_ncl};

fn assert_eval(source: &str, expected: &str) {
    let output = run_ncl(source);
    assert_eq!(output.status.code(), Some(0), "{source}: {output:?}");
    assert!(output.stderr.is_empty(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "{source}"
    );
}

fn assert_error(source: &str, expected: &str) {
    let output = run_ncl(source);
    assert_ne!(output.status.code(), Some(0), "{source}: {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(expected),
        "{source}: {output:?}"
    );
}

#[test]
fn defstruct_boa_constructor_values_survive_gc_stress_and_strict_forwarding() {
    let mut runtime = ncl_runtime::Runtime::new()
        .unwrap_or_else(|error| panic!("runtime initialization failed: {error:?}"));
    runtime
        .compile("(progn (defparameter *boa-default* (list 1 2)) (defstruct (pt (:constructor make-pt (a &optional (b *boa-default*)))) a b) (defstruct (key-pt (:constructor make-key-pt (a &key (c 'sym) &aux (ignored 9)))) a c) (defparameter *boa-symbol* 'x) (defparameter *boa-tag* 'tag) (defparameter *boa-p* (make-pt *boa-symbol*)) (defparameter *boa-key-p* (make-key-pt *boa-symbol* :c *boa-tag*)))")
        .unwrap_or_else(|error| panic!("setup compile failed: {error:?}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    for (source, expected) in [
        ("(pt-a *boa-p*)", "X"),
        ("(pt-b *boa-p*)", "(1 2)"),
        ("(key-pt-c *boa-key-p*)", "TAG"),
    ] {
        assert_eval_with_stress_on(&mut runtime, source, expected);
    }
}

#[test]
fn defstruct_constructor_accessors_predicate_copy_and_print() {
    assert_eval(
        "(progn (defstruct point x y) (let ((p (make-point :x 3 :y 4))) (list (point-p p) (point-x p) (point-y p) (point-p (copy-point p)) p)))",
        "(T 3 4 T #S(POINT :X 3 :Y 4))",
    );
}

#[test]
fn defstruct_nil_slot_is_a_keyword_initializable_slot() {
    assert_eval(
        "(progn (defstruct nil-slot nil) (let ((x (make-nil-slot :nil 42))) (list (nil-slot-nil x) (nil-slot-nil (make-nil-slot)))))",
        "(42 NIL)",
    );
    assert_eval(
        "(progn (defstruct parent-nil (nil 7) x) (defstruct (child-nil (:include parent-nil)) y) (let ((v (make-child-nil :nil 9 :x 3 :y 4))) (setf (child-nil-nil v) 12) (list (parent-nil-nil (make-parent-nil)) (parent-nil-nil v) (child-nil-x v) (child-nil-y v))))",
        "(7 12 3 4)",
    );
    assert_eval(
        "(progn (defstruct constants nil t :key) (let ((v (make-constants :nil 1 :t 2 :key 3))) (list (constants-nil v) (constants-t v) (constants-key v))))",
        "(1 2 3)",
    );
}

#[test]
fn defstruct_nil_slot_expansion_survives_gc_stress() {
    let mut runtime = ncl_runtime::Runtime::new()
        .unwrap_or_else(|error| panic!("runtime initialization failed: {error:?}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    runtime
        .compile("(defstruct stress-nil (nil 7) (x 9))")
        .unwrap_or_else(|error| panic!("definition failed: {error:?}"));
    assert_eval_with_stress_on(
        &mut runtime,
        "(let ((v (make-stress-nil :nil 42))) (list (stress-nil-nil v) (stress-nil-x v)))",
        "(42 9)",
    );
}

#[test]
fn nil_has_a_symbol_name_and_home_package() {
    assert_eval(
        "(list (symbol-name nil) (string nil) (eq (symbol-package nil) (find-package :common-lisp)) (eq (symbol-name nil) (symbol-name nil)))",
        "(\"NIL\" \"NIL\" T T)",
    );
}

#[test]
fn defstruct_typep_and_class_of_work() {
    assert_eval(
        "(progn (defstruct point x) (let ((p (make-point :x 3))) (list (point-x p) (typep p 'point) (class-name (class-of p)))))",
        "(3 T POINT)",
    );
}

#[test]
fn defstruct_include_inherits_slots() {
    assert_eval(
        "(progn (defstruct point x) (defstruct (colored (:include point)) color) (let ((p (make-colored :x 3 :color 4))) (list (point-x p) (colored-color p) (colored-p p))))",
        "(3 4 T)",
    );
}

#[test]
fn defstruct_include_overrides_defaults_and_inherits_parent_defaults() {
    assert_eval(
        "(progn (defstruct parent (x 7) (y 8)) (defstruct (child (:include parent (x 9))) z) (let ((p (make-child))) (list (parent-x p) (parent-y p) (child-z p))))",
        "(9 8 NIL)",
    );
}

#[test]
fn defstruct_include_is_a_parent_type_for_predicate_typep_and_dispatch() {
    assert_eval(
        "(progn (defstruct root x) (defstruct (middle (:include root)) y) (defstruct (leaf (:include middle)) z) (defgeneric depth (object)) (defmethod depth ((object root)) 1) (let ((p (make-leaf :x 4 :y 5 :z 6))) (list (root-p p) (middle-p p) (leaf-p p) (typep p 'root) (typep p 'middle) (root-x p) (depth p))))",
        "(T T T T T 4 1)",
    );
}

#[test]
fn defstruct_read_only_and_disabled_names_are_respected() {
    assert_eval(
        "(progn (defstruct (readonly (:predicate nil) (:copier nil)) (x 1 :read-only t)) (list (fboundp 'readonly-p) (fboundp 'copy-readonly) (readonly-x (make-readonly :x 4))))",
        "(NIL NIL 4)",
    );
}

#[test]
fn defstruct_read_only_does_not_define_a_setf_writer() {
    assert_error(
        "(progn (defstruct readonly (x 1 :read-only t)) (let ((p (make-readonly))) (setf (readonly-x p) 9)))",
        "The function (SETF READONLY-X) is undefined.",
    );
}

#[test]
fn defstruct_boa_constructor_and_conc_name_nil_are_observable() {
    assert_eval(
        "(progn (defstruct (pair (:constructor make-pair (left &optional right &key tag &aux (ignored 99)))) left right tag) (defstruct (bare (:conc-name nil)) value) (let ((p (make-pair 'alpha '(1 2 3) :tag 3)) (b (make-bare :value 7))) (list (pair-left p) (pair-right p) (pair-tag p) (value b))))",
        "(ALPHA (1 2 3) 3 7)",
    );
}

#[test]
fn defstruct_print_function_is_used() {
    assert_eval(
        "(progn (defstruct (point (:print-function show-point)) x) (defun show-point (object stream depth) (write-string \"PRINT-FUNCTION\" stream)) (with-output-to-string (stream) (princ (make-point :x 1) stream)))",
        "\"PRINT-FUNCTION\"",
    );
}

#[test]
fn defstruct_constructor_access_and_copy() {
    assert_eval(
        "(progn (defstruct point x y) (let* ((p (make-point :x 39 :y 40)) (copy (copy-point p))) (list (point-x copy) (point-y copy))))",
        "(39 40)",
    );
}

#[test]
fn defstruct_same_names_are_package_specific_through_the_cli() {
    assert_eval(
        "(defpackage \"NCL-DEFSTRUCT5-P1\" (:use #:cl)) (defpackage \"NCL-DEFSTRUCT5-P2\" (:use #:cl)) (in-package :NCL-DEFSTRUCT5-P1) (defstruct point (x 11) (y 12)) (in-package :NCL-DEFSTRUCT5-P2) (defstruct point (x 21) (y 22) (z 23)) (defstruct (child (:include NCL-DEFSTRUCT5-P1::POINT)) (z 31)) (let* ((p1 (funcall (symbol-function (intern \"MAKE-POINT\" \"NCL-DEFSTRUCT5-P1\")) :x 3)) (p2 (funcall (symbol-function (intern \"MAKE-POINT\" \"NCL-DEFSTRUCT5-P2\")) :z 9)) (child (funcall (symbol-function (intern \"MAKE-CHILD\" \"NCL-DEFSTRUCT5-P2\")) :x 7))) (list (funcall (symbol-function (intern \"POINT-X\" \"NCL-DEFSTRUCT5-P1\")) p1) (funcall (symbol-function (intern \"POINT-Y\" \"NCL-DEFSTRUCT5-P1\")) p1) (funcall (symbol-function (intern \"POINT-X\" \"NCL-DEFSTRUCT5-P2\")) p2) (funcall (symbol-function (intern \"POINT-Y\" \"NCL-DEFSTRUCT5-P2\")) p2) (funcall (symbol-function (intern \"POINT-Z\" \"NCL-DEFSTRUCT5-P2\")) p2) (funcall (symbol-function (intern \"POINT-P\" \"NCL-DEFSTRUCT5-P1\")) p2) (funcall (symbol-function (intern \"POINT-P\" \"NCL-DEFSTRUCT5-P2\")) p2) (typep p1 (intern \"POINT\" \"NCL-DEFSTRUCT5-P1\")) (typep p1 (intern \"POINT\" \"NCL-DEFSTRUCT5-P2\")) (class-name (class-of p1)) (class-name (class-of p2)) (funcall (symbol-function (intern \"POINT-X\" \"NCL-DEFSTRUCT5-P1\")) child) (funcall (symbol-function (intern \"CHILD-Z\" \"NCL-DEFSTRUCT5-P2\")) child) (funcall (symbol-function (intern \"POINT-P\" \"NCL-DEFSTRUCT5-P1\")) child) (with-output-to-string (stream) (princ p1 stream))))",
        "(3 12 21 22 9 NIL T T NIL NCL-DEFSTRUCT5-P1::POINT POINT 7 31 T \"#S(NCL-DEFSTRUCT5-P1::POINT :X 3 :Y 12)\")",
    );
}

#[test]
fn defstruct_names_it_makes_up_are_interned_in_the_current_package() {
    assert_eval(
        "(progn (defstruct #:loose a) (let ((v (make-loose :a 1))) (list (loose-a v) (loose-p (copy-loose v)))))",
        "(1 T)",
    );
    assert_eval(
        "(progn (defstruct :keyed a) (keyed-a (make-keyed :a 2)))",
        "2",
    );
}

#[test]
fn defstruct_uses_symbols_it_is_given_as_the_function_names() {
    assert_eval(
        "(defpackage other (:use)) (progn (defstruct (given (:constructor other::build) (:predicate other::is-one) (:copier other::clone) (:conc-name nil)) other::field) (let ((v (other::clone (other::build :field 3)))) (list (other::is-one v) (other::field v) (fboundp 'make-given) (fboundp 'field))))",
        "(T 3 NIL NIL)",
    );
}

#[test]
fn copy_structure_returns_a_distinct_copy() {
    assert_eval(
        "(progn (defstruct cell a) (let* ((x (make-cell :a 4)) (y (copy-structure x))) (setf (cell-a y) 5) (list (eq x y) (cell-a x) (cell-a y))))",
        "(NIL 4 5)",
    );
}

#[test]
fn a_structure_class_is_disjoint_from_unrelated_types() {
    assert_eval(
        "(progn (defstruct lone) (list (multiple-value-list (subtypep 'lone 'cons)) (multiple-value-list (subtypep 'symbol 'lone)) (multiple-value-list (subtypep (find-class 'lone) 'function)) (multiple-value-list (subtypep 'lone 'structure-object))))",
        "((NIL T) (NIL T) (NIL T) (T T))",
    );
}

#[test]
fn defstruct_rejects_a_sequence_that_cannot_carry_the_option() {
    for source in [
        "(defstruct (bare (:type (vector single-float)) (:predicate bare-p)) a)",
        "(defstruct (tagged (:type (vector single-float)) :named) a)",
    ] {
        assert_eval(
            &format!(
                "(handler-case (progn (eval '{source}) :accepted) (simple-error () :rejected))"
            ),
            ":REJECTED",
        );
    }
    assert_eval(
        "(progn (defstruct (held (:type (vector symbol)) :named) a) (held-a (make-held :a 'b)))",
        "B",
    );
    assert_eval(
        "(deftype tag () 'symbol) (defstruct (aliased (:type (vector tag)) :named) a) (aliased-a (make-aliased :a 'c))",
        "C",
    );
}

#[test]
fn equalp_compares_structures_of_the_same_class_slot_by_slot() {
    assert_eval(
        "(progn (defstruct node a b) (defstruct other a b) (list (equalp (make-node :a 1 :b \"x\") (make-node :a 1.0 :b \"X\")) (equalp (make-node :a (make-node :a #\\q)) (make-node :a (make-node :a #\\Q))) (equalp (make-node :a 1) (make-node :a 2)) (equalp (make-node :b 1) (make-node :b 2)) (equalp (make-node) (make-other)) (equal (make-node) (make-node))))",
        "(T T NIL NIL NIL NIL)",
    );
}

#[test]
fn a_structure_accessor_rejects_an_object_of_another_structure_class() {
    let definitions = "(defstruct pt x) (defstruct other q) (defstruct (pt3 (:include pt)) z)";
    for place in [
        "(pt-x (make-other :q 3))",
        "(pt-x 3)",
        "(pt3-z (make-pt))",
        "(setf (pt-x (make-other :q 3)) 4)",
    ] {
        assert_eval(
            &format!(
                "{definitions} (handler-case {place} (type-error (e) (typep (type-error-datum e) (type-error-expected-type e))))"
            ),
            "NIL",
        );
    }
    assert_eval(
        &format!(
            "{definitions} (let ((v (make-pt3 :x 1 :z 2))) (setf (pt-x v) 5) (list (pt-x v) (pt3-z v)))"
        ),
        "(5 2)",
    );
}

#[test]
fn defstruct_rejects_a_copier_name_or_a_package_it_cannot_use() {
    for form in [
        "(eval '(defstruct (numbered (:copier 5)) x))",
        "(let ((*package* 5)) (eval '(defstruct homeless x)))",
    ] {
        assert_eval(
            &format!("(handler-case (progn {form} :accepted) (error () :rejected))"),
            ":REJECTED",
        );
    }
}

#[test]
fn an_included_reader_of_the_same_name_keeps_the_parent_definition() {
    assert_eval(
        "(progn (defstruct p x) (defstruct (c (:include p) (:conc-name p-)) y) (let ((v (make-p :x 1)) (w (make-c :x 2 :y 3))) (setf (p-x v) 4) (setf (p-x w) 5) (list (p-x v) (p-x w) (p-y w))))",
        "(4 5 3)",
    );
    assert_eval(
        "(progn (defstruct (a (:conc-name nil)) x) (defstruct (b (:include a) (:conc-name nil)) y) (let ((v (make-a :x 1)) (w (make-b :x 2 :y 3))) (setf (x v) 4) (setf (x w) 5) (list (x v) (x w) (y w))))",
        "(4 5 3)",
    );
    assert_eval(
        "(progn (defstruct p x) (defstruct (c (:include p)) y) (defstruct (g (:include c) (:conc-name p-)) z) (let ((v (make-p :x 1)) (w (make-g :x 2 :y 3 :z 4))) (setf (p-x v) 5) (list (p-x v) (p-x w) (p-y w) (p-z w) (c-x w))))",
        "(5 2 3 4 2)",
    );
}
