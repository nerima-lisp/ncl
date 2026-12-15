//! End-to-end tests for long-form custom method combinations.

#[path = "common/mod.rs"]
mod common;

use std::path::Path;
use std::process::{Command, Output};

fn run_eval(source: &str) -> Output {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ansi_harness");
    let source = format!("(progn (load \"random-aux.lsp\") {source})");
    let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
    command.current_dir(fixture_dir).args(["--eval", &source]);
    common::run_command(&mut command)
}

#[test]
fn qualifier_groups_chain_around_and_primary_methods_in_specificity_order() {
    // CLHS 7.6.6.3 defines method-group selection and CALL-METHOD chaining.
    let source = r"
        (progn
          (define-method-combination chain-cases nil
            ((around-methods (:around)) (primary-methods ()))
            (let ((around (car around-methods)))
              (list 'call-method around primary-methods)))
          (defgeneric chain-probe (value)
            (:method-combination chain-cases :most-specific-first))
          (defmethod chain-probe :around ((value integer))
            (list :around (call-next-method)))
          (defmethod chain-probe ((value integer))
            (list :integer (call-next-method)))
          (defmethod chain-probe ((value number)) :number)
          (chain-probe 1))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(:AROUND (:INTEGER :NUMBER))"
    );
}

#[test]
fn method_groups_filter_qualifiers_and_skip_inapplicable_methods() {
    // CLHS 7.6.6.3 defines method-group qualifier and specializer matching.
    let source = r"
        (progn
          (define-method-combination exact-group nil
            ((selected (:pick)) (other-methods (:other)))
            (list 'call-method (car selected)))
          (defgeneric exact-group-probe (value)
            (:method-combination exact-group))
          (defmethod exact-group-probe :pick ((value integer)) :picked)
          (defmethod exact-group-probe :other ((value integer)) :other)
          (defmethod exact-group-probe :pick ((value string)) :wrong-specializer)
          (exact-group-probe 1))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), ":PICKED");
}

#[test]
fn arguments_key_preserves_supplied_p_and_non_nil_initform() {
    // CLHS DEFINE-METHOD-COMBINATION and 3.4.1.4 define :arguments key mapping.
    let source = r"
        (progn
          (define-method-combination key-argument-probe nil
            ((methods ()))
            (:arguments &key (mode :fallback mode-supplied-p))
            `(list (if ,mode-supplied-p :supplied :omitted) ,mode))
          (defgeneric key-argument-probe (&key mode)
            (:method-combination key-argument-probe))
          (defmethod key-argument-probe (&key mode) :method)
          (list (key-argument-probe)
                (key-argument-probe :mode nil)))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "((:OMITTED :FALLBACK) (:SUPPLIED NIL))"
    );
}

#[test]
fn arguments_key_ignores_call_site_collision_with_supplied_p_keyword() {
    // A declared key matching the generated supplied-p key must keep its call-site value.
    let source = r"
        (progn
          (define-method-combination supplied-key-collision nil
            ((methods ()))
            (:arguments &key (flag nil flag-supplied-p) ncl-dmc-supplied-p-0)
            `(list ,flag-supplied-p
                   ,ncl-dmc-supplied-p-0
                   (call-method ,(first methods))))
          (defgeneric supplied-key-collision-probe (&key flag ncl-dmc-supplied-p-0)
            (:method-combination supplied-key-collision))
          (defmethod supplied-key-collision-probe (&key flag ncl-dmc-supplied-p-0)
            (list ncl-dmc-supplied-p-0))
          (supplied-key-collision-probe :ncl-dmc-supplied-p-0 :attacker))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(NIL :ATTACKER (:ATTACKER))"
    );
}

#[test]
fn empty_arguments_clause_runs_the_method_combination_body() {
    // CLHS 7.6.6.3 permits an empty lambda list in the :ARGUMENTS clause.
    let source = r"
        (progn
          (define-method-combination empty-arguments-probe nil
            ((primary () :required t))
            (:arguments)
            `(list :empty-arguments
                   (call-method ,(first primary))))
          (defgeneric empty-arguments-probe-test (value)
            (:method-combination empty-arguments-probe))
          (defmethod empty-arguments-probe-test ((value integer)) :method-result)
          (empty-arguments-probe-test 17))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(:EMPTY-ARGUMENTS :METHOD-RESULT)"
    );
}

#[test]
fn standard_dispatch_orders_qualifiers_and_forwards_next_arguments() {
    // CLHS 7.6.6.2 specifies standard method order and call-next-method behavior.
    let source = r"
        (progn
          (defparameter *standard-dispatch-order* nil)
          (defgeneric standard-dispatch-probe (value))
          (defmethod standard-dispatch-probe :around ((value integer))
            (setq *standard-dispatch-order*
                  (cons :around-in *standard-dispatch-order*))
            (let ((result (call-next-method)))
              (setq *standard-dispatch-order*
                    (cons :around-out *standard-dispatch-order*))
              result))
          (defmethod standard-dispatch-probe :before ((value integer))
            (setq *standard-dispatch-order*
                  (cons :before-integer *standard-dispatch-order*)))
          (defmethod standard-dispatch-probe :before ((value number))
            (setq *standard-dispatch-order*
                  (cons :before-number *standard-dispatch-order*)))
          (defmethod standard-dispatch-probe ((value integer))
            (setq *standard-dispatch-order*
                  (cons :primary-integer *standard-dispatch-order*))
            (list :integer (next-method-p)
                  (call-next-method (+ value 1))))
          (defmethod standard-dispatch-probe ((value number))
            (setq *standard-dispatch-order*
                  (cons :primary-number *standard-dispatch-order*))
            (list :number (next-method-p) value))
          (defmethod standard-dispatch-probe :after ((value integer))
            (setq *standard-dispatch-order*
                  (cons :after-integer *standard-dispatch-order*)))
          (defmethod standard-dispatch-probe :after ((value number))
            (setq *standard-dispatch-order*
                  (cons :after-number *standard-dispatch-order*)))
          (let ((result (standard-dispatch-probe 1)))
            (list result (reverse *standard-dispatch-order*))))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "((:INTEGER T (:NUMBER NIL 2)) (:AROUND-IN :BEFORE-INTEGER :BEFORE-NUMBER :PRIMARY-INTEGER :PRIMARY-NUMBER :AFTER-NUMBER :AFTER-INTEGER :AROUND-OUT))"
    );
}

#[test]
fn and_method_combination_stops_after_the_first_nil_result() {
    // CLHS 7.6.6.4 defines AND method combination as short-circuiting at NIL.
    let source = r"
        (progn
          (defparameter *and-method-order* nil)
          (defgeneric short-and-probe (value)
            (:method-combination and))
          (defmethod short-and-probe and ((value integer))
            (setq *and-method-order* (cons :integer *and-method-order*))
            t)
          (defmethod short-and-probe and ((value number))
            (setq *and-method-order* (cons :number *and-method-order*))
            nil)
          (defmethod short-and-probe and ((value t))
            (setq *and-method-order* (cons :t *and-method-order*))
            :unreached)
          (and (null (short-and-probe 1))
               (eq (car *and-method-order*) :number)
               (eq (cadr *and-method-order*) :integer)
               (null (cddr *and-method-order*))))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "T");
}

#[test]
fn defgeneric_method_option_installs_a_callable_method() {
    // CLHS DEFGENERIC specifies inline :METHOD options.
    let source = r"
        (progn
          (defgeneric inline-method-probe (value)
            (:method ((value integer)) :from-defgeneric))
          (inline-method-probe 1))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        ":FROM-DEFGENERIC"
    );
}

#[test]
fn qualifier_predicates_select_the_weighted_method_at_each_boundary() {
    // CLHS DEFINE-METHOD-COMBINATION specifies predicate groups. CLHS RANDOM
    // returns a value below its limit, so a total weight of one fixes it at zero.
    let source = r"
        (progn
          (defun integer-qualifier-p (qualifiers)
            (typep qualifiers '(cons integer null)))
          (define-method-combination weighted-probe nil
            ((methods integer-qualifier-p))
            (let ((clauses
                    (mapcar #'(lambda (method)
                                (let ((weight (car (method-qualifiers method))))
                                  (list weight (list 'call-method method))))
                            methods)))
              (cons 'rcase clauses)))
          (defgeneric weighted-first (value)
            (:method-combination weighted-probe))
          (defmethod weighted-first 1 ((value integer)) :specific)
          (defmethod weighted-first 0 ((value t)) :general)
          (defgeneric weighted-last (value)
            (:method-combination weighted-probe))
          (defmethod weighted-last 0 ((value integer)) :specific)
          (defmethod weighted-last 1 ((value t)) :general)
          (list (weighted-first 1) (weighted-last 1)))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(:SPECIFIC :GENERAL)"
    );
}

#[test]
fn malformed_long_form_method_combinations_are_rejected() {
    // CLHS 7.6.6.3 requires valid method-group specifiers and method-combination options.
    let cases = [
        (
            "group without a variable",
            "(define-method-combination no-group nil (()))",
            "TypeError",
        ),
        (
            "non-symbol combination name",
            "(defgeneric invalid-combination (value) (:method-combination \"not-a-combination\"))",
            "PROGRAM-ERROR condition",
        ),
        (
            "undefined custom combination",
            "(defgeneric unknown-combination (value) (:method-combination unknown-combination))",
            "PROGRAM-ERROR condition",
        ),
    ];

    for (name, source, expected) in cases {
        let output = run_eval(source);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{name}: {output:?}"
        );
    }
}

#[test]
fn invalid_long_form_method_group_order_signals_an_error() {
    // CLHS 7.6.6.3 restricts a method-group :ORDER form to two values.
    let source = r"
        (progn
          (define-method-combination ordered nil
            ((methods () :order :sideways))
            (first methods))
          (defgeneric invalid-order-probe (value)
            (:method-combination ordered))
          (defmethod invalid-order-probe ((value t)) :method)
          (invalid-order-probe 1))
    ";
    let output = run_eval(source);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Invalid method group order"),
        "{output:?}"
    );
}

#[test]
fn method_qualifiers_rejects_values_that_are_not_methods() {
    // CLHS 7.7 defines METHOD-QUALIFIERS as a standard generic function on methods.
    for (name, source) in [
        ("integer", "(ncl-mop:method-qualifiers 42)"),
        (
            "short list",
            "(ncl-mop:method-qualifiers (list :not-a-method))",
        ),
    ] {
        let output = run_eval(source);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(" is not of type "),
            "{name}: {output:?}"
        );
    }
}

#[test]
fn standard_print_name_in_another_package_uses_custom_dispatch() {
    // CLHS 7.6.6 treats method-combination names as symbols, including package identity.
    let source = r#"
        (let* ((foo-package (make-package "FOO" :use nil))
               (foo-standard (intern "STANDARD" foo-package)))
          (list
            (handler-case
                (progn
                  (eval `(defgeneric undefined-standard-probe (value)
                           (:method-combination ,foo-standard)))
                  :accepted)
              (error () :rejected))
            (progn
              (eval `(define-method-combination ,foo-standard nil
                       ((primary () :required t))
                       (list 'call-method (first primary))))
              (eval `(defgeneric foo-standard-probe (value)
                       (:method-combination ,foo-standard)))
              (eval '(defmethod foo-standard-probe ((value integer))
                       :custom-standard))
              (foo-standard-probe 1))))
    "#;
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(:REJECTED :CUSTOM-STANDARD)"
    );
}

#[test]
fn argument_defaults_use_preceding_forms_and_optional_supplied_p() {
    // CLHS 7.6.6 and 3.4.1 define :ARGUMENTS initform and supplied-p binding.
    let source = r"
        (progn
          (define-method-combination argument-default-forms nil
            ((methods *))
            (:arguments input
              &optional (optional (list 'list :optional input) optional-p)
              &key (keyword (list 'list :keyword input) keyword-p))
            `(list ,optional ,optional-p ,keyword ,keyword-p
                   (call-method ,(first methods))))
          (defgeneric argument-default-forms-probe (input &key keyword)
            (:method-combination argument-default-forms))
          (defmethod argument-default-forms-probe ((input t) &key keyword) :method)
          (list (argument-default-forms-probe :no-key)
                (argument-default-forms-probe :with-key :keyword :value)))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(((:OPTIONAL :NO-KEY) NIL (:KEYWORD :NO-KEY) NIL :METHOD) \
         ((:OPTIONAL :WITH-KEY) NIL :VALUE T :METHOD))"
    );
}

#[test]
fn qualifier_predicates_test_each_method_left_to_right() {
    // CLHS DEFINE-METHOD-COMBINATION tests methods against predicates left-to-right.
    let source = r"
        (progn
          (defparameter *method-group-predicate-order* nil)
          (defun record-first-method-group (qualifiers)
            (push (list :first (first qualifiers)) *method-group-predicate-order*)
            nil)
          (defun record-second-method-group (qualifiers)
            (push (list :second (first qualifiers)) *method-group-predicate-order*)
            t)
          (define-method-combination method-group-predicate-order nil
            ((first-group record-first-method-group)
             (second-group record-second-method-group))
            `(list (reverse *method-group-predicate-order*)
                   ,@(mapcar (lambda (method) `(call-method ,method)) second-group)))
          (defgeneric method-group-predicate-order-probe (value)
            (:method-combination method-group-predicate-order))
          (defmethod method-group-predicate-order-probe :specific ((value integer)) :specific)
          (defmethod method-group-predicate-order-probe :general ((value t)) :general)
          (method-group-predicate-order-probe 1))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(((:FIRST :SPECIFIC) (:SECOND :SPECIFIC) \
         (:FIRST :GENERAL) (:SECOND :GENERAL)) :SPECIFIC :GENERAL)"
    );
}

#[test]
fn predicate_group_accepts_equal_specializers_with_distinct_qualifiers() {
    // CLHS 7.6.6.1.2 leaves the order of equal-specializer, distinct-qualifier
    // methods to the combination body; a predicate group admits both.
    let source = r"
        (progn
          (defun accept-every-method-qualifier (qualifiers)
            (declare (ignore qualifiers))
            t)
          (define-method-combination predicate-order-ambiguity nil
            ((methods accept-every-method-qualifier))
            `(progn ,@(mapcar (lambda (method) `(call-method ,method)) methods)))
          (defgeneric predicate-order-ambiguity-probe (value)
            (:method-combination predicate-order-ambiguity))
          (defmethod predicate-order-ambiguity-probe :left ((value integer)) :left)
          (defmethod predicate-order-ambiguity-probe :right ((value integer)) :right)
          (predicate-order-ambiguity-probe 1))
    ";
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let result = stdout.trim();
    assert!(
        result == ":LEFT" || result == ":RIGHT",
        "predicate group should return a method result, got {result:?}"
    );
}

fn assert_eval_prints(source: &str, expected: &str) {
    let output = run_eval(source);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
}

#[test]
fn short_form_definition_accepts_order_option_through_defgeneric() {
    // CLHS 7.6.6.4: a short-form combination takes :most-specific-first or :most-specific-last.
    let source = r"
        (progn
          (define-method-combination collect :operator list)
          (defgeneric collect-probe (value)
            (:method-combination collect :most-specific-last))
          (defmethod collect-probe collect ((value integer)) 1)
          (defmethod collect-probe collect ((value number)) 2)
          (collect-probe 5))
    ";
    assert_eval_prints(source, "(2 1)");
}

#[test]
fn short_form_redefinition_replaces_and_is_replaced_by_long_form() {
    // CLHS 7.6.6.4: redefining a combination name replaces the previous definition.
    let source = r"
        (progn
          (defvar *short*) (defvar *long*) (defvar *again*)
          (define-method-combination swap :operator +)
          (defgeneric swap-short (value) (:method-combination swap))
          (defmethod swap-short swap ((value integer)) 3)
          (defmethod swap-short swap ((value number)) 4)
          (setq *short* (swap-short 5))
          (define-method-combination swap nil ((primary ()))
            `(+ 100 ,@(mapcar (lambda (method) `(call-method ,method)) primary)))
          (defgeneric swap-long (value) (:method-combination swap))
          (defmethod swap-long ((value integer)) 3)
          (defmethod swap-long ((value number)) 4)
          (setq *long* (swap-long 5))
          (define-method-combination swap :operator *)
          (defgeneric swap-again (value) (:method-combination swap))
          (defmethod swap-again swap ((value integer)) 3)
          (defmethod swap-again swap ((value number)) 4)
          (setq *again* (swap-again 5))
          (list *short* *long* *again*))
    ";
    assert_eval_prints(source, "(7 107 12)");
}
