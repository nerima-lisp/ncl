//! Integration tests for methods on initialization generic functions.

use ncl_runtime::Runtime;
use ncl_sys::Word;

#[test]
fn warm_dispatch_observes_condition_class_redefinitions() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(define-condition ncl-condition-a (error) ())",
        "(define-condition ncl-condition-b (error) ())",
        "(define-condition ncl-condition-child (ncl-condition-a) ())",
        "(defgeneric ncl-condition-probe (object))",
        "(defmethod ncl-condition-probe ((object ncl-condition-a)) :a)",
        "(defmethod ncl-condition-probe ((object ncl-condition-b)) :b)",
        "(defparameter *ncl-old-condition* (make-condition 'ncl-condition-child))",
        "(ncl-condition-probe *ncl-old-condition*)",
        "(ncl-condition-probe *ncl-old-condition*)",
        "(define-condition ncl-condition-child (ncl-condition-b) ())",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let form = "(let ((new (make-condition 'ncl-condition-child))) \
        (and (eq (ncl-condition-probe *ncl-old-condition*) :a) \
             (eq (ncl-condition-probe new) :b)))";
    assert_eq!(
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}")),
        Word::TRUE
    );
    runtime
        .eval("(define-condition ncl-condition-child (ncl-condition-b) ())")
        .unwrap_or_else(|error| panic!("redefinition: {error}"));
    let form = "(eq (ncl-condition-probe (make-condition 'ncl-condition-child)) :b)";
    assert_eq!(
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}")),
        Word::TRUE
    );
}

#[test]
fn make_instance_works_with_standard_packages_locked() {
    for package in ["COMMON-LISP", "NCL-MOP", "KEYWORD"] {
        for warm in [false, true] {
            let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
            runtime
                .eval("(defclass ncl-lock-probe () ((value :initarg :value :initform 17)))")
                .unwrap_or_else(|error| panic!("class: {error}"));
            if warm {
                runtime
                    .eval("(make-instance 'ncl-lock-probe :value 23)")
                    .unwrap_or_else(|error| panic!("warm: {error}"));
            }
            let form = format!(
                "(let ((package (find-package \"{package}\"))) (ncl-ext:lock-package package) \
                 (unwind-protect \
                   (and (= (slot-value (make-instance 'ncl-lock-probe) 'value) 17) \
                        (= (slot-value (make-instance 'ncl-lock-probe :value 23) 'value) 23)) \
                   (ncl-ext:unlock-package package)))"
            );
            let result = runtime
                .eval(&form)
                .unwrap_or_else(|error| panic!("{package}, warm={warm}: {error}"));
            assert_eq!(result, Word::TRUE, "{package}, warm={warm}");
        }
    }
}

#[test]
fn make_instance_rechecks_class_after_find_class_changes() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defclass ncl-find-old () ((old :initform 11)))",
        "(defclass ncl-find-new () ((new :initform 29)))",
        "(make-instance 'ncl-find-old)",
        "(make-instance 'ncl-find-old)",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval("(let ((class (find-class 'ncl-find-new))) (setf (find-class 'ncl-find-old) class) (let ((instance (make-instance 'ncl-find-old))) (and (eq (class-of instance) class) (= (slot-value instance 'new) 29))))")
        .unwrap_or_else(|error| panic!("find-class change: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn warm_initialization_dispatch_observes_added_and_removed_methods() {
    for (generic, parameters) in [
        (
            "make-instance",
            "((class (eql (find-class 'ncl-warm-probe))) &rest args)",
        ),
        (
            "allocate-instance",
            "((class (eql (find-class 'ncl-warm-probe))) &rest args)",
        ),
        (
            "initialize-instance",
            "((object ncl-warm-probe) &rest args)",
        ),
        (
            "shared-initialize",
            "((object ncl-warm-probe) slots &rest args)",
        ),
    ] {
        for qualifier in [":before", ":after", ":around"] {
            let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
            for form in [
                "(defclass ncl-warm-probe () ())",
                "(defparameter *ncl-warm-count* 0)",
                "(make-instance 'ncl-warm-probe)",
                "(make-instance 'ncl-warm-probe)",
            ] {
                runtime
                    .eval(form)
                    .unwrap_or_else(|error| panic!("{form}: {error}"));
            }
            let body = if qualifier == ":around" {
                "(incf *ncl-warm-count*) (call-next-method)"
            } else {
                "(incf *ncl-warm-count*)"
            };
            let add = format!(
                "(defparameter *ncl-warm-method* (defmethod {generic} {qualifier} {parameters} {body}))"
            );
            runtime
                .eval(&add)
                .unwrap_or_else(|error| panic!("{add}: {error}"));
            let called = runtime
                .eval("(progn (make-instance 'ncl-warm-probe) (= *ncl-warm-count* 1))")
                .unwrap_or_else(|error| panic!("{generic}: {error}"));
            assert_eq!(called, Word::TRUE, "{generic} {qualifier}: added");
            let remove = format!("(remove-method #'{generic} *ncl-warm-method*)");
            runtime
                .eval(&remove)
                .unwrap_or_else(|error| panic!("{remove}: {error}"));
            let result = runtime
                .eval("(progn (make-instance 'ncl-warm-probe) (= *ncl-warm-count* 1))")
                .unwrap_or_else(|error| panic!("{generic}: {error}"));
            assert_eq!(result, Word::TRUE, "{generic} {qualifier}");
        }
    }
}

#[test]
fn warm_make_instance_observes_unbound_inner_functions() {
    for name in [
        "allocate-instance",
        "initialize-instance",
        "shared-initialize",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        for form in [
            "(defclass ncl-unbound-inner () ())",
            "(make-instance 'ncl-unbound-inner)",
            "(make-instance 'ncl-unbound-inner)",
        ] {
            runtime
                .eval(form)
                .unwrap_or_else(|error| panic!("{form}: {error}"));
        }
        let form = format!(
            "(let ((old (fdefinition '{name}))) \
               (unwind-protect \
                 (progn (fmakunbound '{name}) \
                   (handler-case (progn (make-instance 'ncl-unbound-inner) nil) \
                     (undefined-function () t))) \
                 (setf (fdefinition '{name}) old)))"
        );
        let result = runtime
            .eval(&form)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(result, Word::TRUE, "{name}");
    }
}

#[test]
fn warm_make_instance_calls_replaced_inner_functions() {
    for name in [
        "allocate-instance",
        "initialize-instance",
        "shared-initialize",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        for form in [
            "(defclass ncl-replaced-inner () ())",
            "(defparameter *ncl-inner-called* nil)",
            "(make-instance 'ncl-replaced-inner)",
            "(make-instance 'ncl-replaced-inner)",
        ] {
            runtime
                .eval(form)
                .unwrap_or_else(|error| panic!("{form}: {error}"));
        }
        let form = format!(
            "(let ((old (fdefinition '{name}))) \
               (unwind-protect \
                 (progn (setf (fdefinition '{name}) \
                          (lambda (&rest args) (declare (ignore args)) \
                            (setq *ncl-inner-called* t) (error \"replacement\"))) \
                        (handler-case (make-instance 'ncl-replaced-inner) (error () nil)) \
                        *ncl-inner-called*) \
                 (setf (fdefinition '{name}) old)))"
        );
        let result = runtime
            .eval(&form)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(result, Word::TRUE, "{name}");
    }
}

#[test]
fn warm_make_instance_works_during_and_after_trace() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defclass ncl-traced-inner () ((value :initform 31)))",
        "(make-instance 'ncl-traced-inner)",
        "(make-instance 'ncl-traced-inner)",
        "(trace initialize-instance)",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    for form in [
        "(let* ((stream (make-string-output-stream)) (*trace-output* stream)) (and (= (slot-value (make-instance 'ncl-traced-inner) 'value) 31) (plusp (length (get-output-stream-string stream)))))",
        "(progn (untrace initialize-instance) (= (slot-value (make-instance 'ncl-traced-inner) 'value) 31))",
    ] {
        let result = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(result, Word::TRUE);
    }
}

#[test]
fn default_initarg_reselects_initialization_method_after_definition() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-default-method-count* 0)",
        "(defclass ncl-default-method-change () ((value :initarg :value))
           (:default-initargs :value
             (progn
               (defmethod initialize-instance :after ((object ncl-default-method-change) &key)
                 (incf *ncl-default-method-count*))
               73)))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((object (make-instance 'ncl-default-method-change)))
        (and (= (slot-value object 'value) 73) (= *ncl-default-method-count* 1)))",
        )
        .unwrap_or_else(|error| panic!("default initarg: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn change_class_without_added_slots_uses_nil_selection() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-empty-added-slots* 0)",
        "(defclass ncl-empty-old () ((value :initarg :value)))",
        "(defclass ncl-empty-new () ((value :initarg :value)))",
        "(defmethod shared-initialize :before ((object ncl-empty-new) (slots (eql nil)) &rest args)
           (declare (ignore args)) (incf *ncl-empty-added-slots*))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let* ((object (make-instance 'ncl-empty-old :value 41))
                                     (changed (change-class object 'ncl-empty-new)))
        (and (eq object changed) (typep changed 'ncl-empty-new)
             (= (slot-value changed 'value) 41) (= *ncl-empty-added-slots* 1)))",
        )
        .unwrap_or_else(|error| panic!("change-class: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn obsolete_by_name_and_class_returns_same_class_and_keeps_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defclass ncl-obsolete-return () ((value :initarg :value)))")
        .unwrap_or_else(|error| panic!("class: {error}"));
    let result = runtime
        .eval(
            "(let* ((class (find-class 'ncl-obsolete-return))
                                     (object (make-instance class :value 67)))
        (and (eq (make-instances-obsolete 'ncl-obsolete-return) class)
             (eq (make-instances-obsolete class) class)
             (= (slot-value object 'value) 67)))",
        )
        .unwrap_or_else(|error| panic!("make-instances-obsolete: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn initialization_method_without_optional_parameters_keeps_base_behavior() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-initialized* nil)",
        "(defclass ncl-init-no-keys () ((value :initform 17)))",
        "(defmethod initialize-instance :after ((object ncl-init-no-keys))
           (setq *ncl-initialized* t))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((object (make-instance 'ncl-init-no-keys)))
                 (and *ncl-initialized* (= (slot-value object 'value) 17)))",
        )
        .unwrap_or_else(|error| panic!("initialization method failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn initialization_methods_preserve_base_and_accumulate() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-init-after* nil)",
        "(defparameter *ncl-init-before* nil)",
        "(defparameter *ncl-shared-before* nil)",
        "(defclass ncl-init-with-keys () ((value :initarg :value)))",
        "(defmethod initialize-instance :after
             ((object ncl-init-with-keys) &rest initargs &key &allow-other-keys)
           (setq *ncl-init-after* t))",
        "(defparameter *ncl-init-function* #'initialize-instance)",
        "(defmethod initialize-instance :before
             ((object ncl-init-with-keys) &rest initargs &key &allow-other-keys)
           (setq *ncl-init-before* t))",
        "(defmethod shared-initialize :before
             ((object ncl-init-with-keys) slots &rest initargs &key &allow-other-keys)
           (setq *ncl-shared-before* t))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((object (make-instance 'ncl-init-with-keys :value 23)))
                 (and (eq *ncl-init-function* #'initialize-instance)
                      *ncl-init-after* *ncl-init-before* *ncl-shared-before*
                      (= (slot-value object 'value) 23)))",
        )
        .unwrap_or_else(|error| panic!("initialization methods failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn make_instance_returns_instance_when_around_method_returns_another_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defclass ncl-init-around () ((value :initform 17)))",
        "(defmethod initialize-instance :around ((object ncl-init-around) &key) (call-next-method) :done)",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime.eval("(let ((object (make-instance (quote ncl-init-around)))) (and (typep object (quote ncl-init-around)) (= (slot-value object (quote value)) 17)))")
        .unwrap_or_else(|error| panic!("make-instance: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn initialization_primary_calls_base_for_initargs_and_initforms() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-primary-initialized* nil)",
        "(defclass ncl-init-primary () ((supplied :initarg :supplied) (defaulted :initform 17)))",
        "(defmethod initialize-instance ((object ncl-init-primary) &key) (call-next-method) (setq *ncl-primary-initialized* t) object)",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime.eval("(let ((object (make-instance (quote ncl-init-primary) :supplied 23))) (and *ncl-primary-initialized* (= (slot-value object (quote supplied)) 23) (= (slot-value object (quote defaulted)) 17)))")
        .unwrap_or_else(|error| panic!("primary initialization: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn reinitialize_instance_updates_only_supplied_slots() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.eval("(defclass ncl-reinit-probe () ((supplied :initarg :supplied) (defaulted :initform 17)))")
        .unwrap_or_else(|error| panic!("class: {error}"));
    let result = runtime.eval("(let ((object (make-instance (quote ncl-reinit-probe) :supplied 23))) (reinitialize-instance object :supplied 42) (and (= (slot-value object (quote supplied)) 42) (= (slot-value object (quote defaulted)) 17)))")
        .unwrap_or_else(|error| panic!("reinitialization: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn reinitialization_rejects_unknown_keys_without_mutating_other_instances() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-reinit-allow-called* nil)",
        "(defclass ncl-reinit-allow () ((value :initarg :value)))",
        "(defclass ncl-reinit-reject () ((value :initarg :value)))",
        "(defmethod reinitialize-instance :after ((object ncl-reinit-allow) &key &allow-other-keys) (setq *ncl-reinit-allow-called* t))",
        "(defparameter *ncl-reinit-rejected* (make-instance 'ncl-reinit-reject :value 17))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let allowed = runtime
        .eval("(let ((object (make-instance 'ncl-reinit-allow :value 17))) (reinitialize-instance object :value 23 :extra 42) (and *ncl-reinit-allow-called* (= (slot-value object 'value) 23)))")
        .unwrap_or_else(|error| panic!("allowed reinitialization: {error}"));
    assert_eq!(allowed, Word::TRUE);
    let rejected = runtime
        .eval("(handler-case (progn (reinitialize-instance *ncl-reinit-rejected* :value 23 :extra 42) nil) (program-error () t))")
        .unwrap_or_else(|error| panic!("rejected reinitialization: {error}"));
    assert_eq!(rejected, Word::TRUE);
    let unchanged = runtime
        .eval("(= (slot-value *ncl-reinit-rejected* 'value) 17)")
        .unwrap_or_else(|error| panic!("rejected instance: {error}"));
    assert_eq!(unchanged, Word::TRUE);
    let valid = runtime
        .eval("(progn (reinitialize-instance *ncl-reinit-rejected* :value 23) (= (slot-value *ncl-reinit-rejected* 'value) 23))")
        .unwrap_or_else(|error| panic!("valid reinitialization: {error}"));
    assert_eq!(valid, Word::TRUE);
}

#[test]
fn reinitialization_calls_shared_initialize_with_nil() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-reinit-slots* :unseen)",
        "(defclass ncl-reinit-shared () ((value :initarg :value)))",
        "(defmethod shared-initialize :before ((object ncl-reinit-shared) slots &rest args) \
           (declare (ignore args)) (setq *ncl-reinit-slots* slots))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((object (make-instance 'ncl-reinit-shared :value 1))) \
        (setq *ncl-reinit-slots* :unseen) (reinitialize-instance object :value 2) \
        (and (null *ncl-reinit-slots*) (= (slot-value object 'value) 2)))",
        )
        .unwrap_or_else(|error| panic!("reinitialization: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn odd_initargs_signal_before_a_user_around_method() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-odd-called* nil)",
        "(defclass ncl-odd-initargs () ())",
        "(defmethod make-instance :around ((class (eql (find-class 'ncl-odd-initargs))) &rest args) \
           (declare (ignore args)) (setq *ncl-odd-called* t) (call-next-method))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(and \
        (handler-case (progn (make-instance (find-class 'ncl-odd-initargs) :broken) nil) \
          (program-error () t)) \
        (null *ncl-odd-called*))",
        )
        .unwrap_or_else(|error| panic!("odd initargs: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn saved_initialize_function_observes_added_and_removed_methods() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defclass ncl-saved-init () ())",
        "(defparameter *ncl-saved-init* #'initialize-instance)",
        "(defparameter *ncl-saved-init-count* 0)",
        "(defparameter *ncl-saved-init-method* \
           (defmethod initialize-instance :after ((object ncl-saved-init) &rest args) \
             (declare (ignore args)) (incf *ncl-saved-init-count*)))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((object (allocate-instance (find-class 'ncl-saved-init)))) \
        (funcall *ncl-saved-init* object) \
        (remove-method #'initialize-instance *ncl-saved-init-method*) \
        (funcall *ncl-saved-init* object) \
        (and (eq *ncl-saved-init* #'initialize-instance) (= *ncl-saved-init-count* 1)))",
        )
        .unwrap_or_else(|error| panic!("saved initialization function: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn unfinalized_class_does_not_evaluate_default_initargs() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *ncl-default-evaluations* 0)",
        "(defclass ncl-forward-child (ncl-forward-parent) () \
            (:default-initargs :x (incf *ncl-default-evaluations*)))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(let ((class (find-class 'ncl-forward-child))) \
        (and (typep class 'standard-class) (not (ncl-mop::class-finalized-p class)) \
             (handler-case (progn (make-instance class) nil) (error () t)) \
             (zerop *ncl-default-evaluations*)))",
        )
        .unwrap_or_else(|error| panic!("unfinalized class: {error}"));
    assert_eq!(result, Word::TRUE);
}
