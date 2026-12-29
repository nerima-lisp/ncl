//! End-to-end tests for the functions of the CLOS object and method protocols.

#[path = "common/mod.rs"]
mod common;

use std::process::Command;

fn assert_eval(source: &str, expected: &str) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
    command.args(["--eval", source]);
    let output = common::run_command(&mut command);
    assert!(output.status.success(), "{source}: {output:?}");
    assert!(output.stderr.is_empty(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        expected,
        "{source}"
    );
}

#[test]
fn audit3_methods_keep_the_class_captured_at_definition() {
    assert_eval(
        "(progn
           (defclass original () ())
           (defclass replacement () ())
           (defgeneric class-binding-probe (x))
           (defmethod class-binding-probe ((x t)) :other)
           (defmethod class-binding-probe ((x original)) :original)
           (let ((old (make-instance 'original))
                 (new (make-instance 'replacement)))
             (setf (find-class 'original) (find-class 'replacement))
             (list (class-binding-probe old) (class-binding-probe new))))",
        "(:ORIGINAL :OTHER)",
    );
}

#[test]
fn allocate_instance_leaves_every_slot_unbound() {
    // CLHS ALLOCATE-INSTANCE: the new instance's slots are not initialized.
    assert_eval(
        "(progn (defclass cell () ((a :initform 1) (b :initarg :b)))
           (let ((cell (allocate-instance (find-class 'cell) :b 2)))
             (list (typep cell 'cell) (slot-boundp cell 'a) (slot-boundp cell 'b))))",
        "(T NIL NIL)",
    );
}

#[test]
fn methods_are_found_computed_removed_and_added() {
    assert_eval(
        "(progn
           (defgeneric probe (x) (:method ((x t)) :t) (:method ((x integer)) :integer))
           (let* ((gf #'probe)
                  (integer (find-method gf nil (list (find-class 'integer))))
                  (other (find-method gf nil (list (find-class 't)))))
             (list (equal (compute-applicable-methods gf '(1)) (list integer other))
                   (equal (compute-applicable-methods gf '(a)) (list other))
                   (eq (remove-method gf integer) gf)
                   (probe 1)
                   (eq (add-method gf integer) gf)
                   (probe 1))))",
        "(T T T :T T :INTEGER)",
    );
}

#[test]
fn a_method_moves_between_generic_functions_only_after_removal() {
    // CLHS ADD-METHOD signals an error for a method of another generic function.
    assert_eval(
        "(progn
           (defgeneric from (x) (:method ((x integer)) :moved))
           (defgeneric to (x))
           (let ((method (find-method #'from nil (list (find-class 'integer)))))
             (list (handler-case (progn (add-method #'to method) :added) (error () :error))
                   (progn (remove-method #'from method) (add-method #'to method) (to 1)))))",
        "(:ERROR :MOVED)",
    );
}

#[test]
fn ensure_generic_function_creates_then_keeps_the_generic_function() {
    assert_eval(
        "(let ((gf (ensure-generic-function 'made)))
           (eval '(defmethod made ((x integer)) :integer))
           (list (eq gf (ensure-generic-function 'made))
                 (funcall gf 1)
                 (handler-case (ensure-generic-function 'car) (error () :error))))",
        "(T :INTEGER :ERROR)",
    );
}

#[test]
fn load_forms_of_an_instance_rebuild_its_bound_slots() {
    assert_eval(
        "(progn (defclass pair () ((a :initarg :a) (b :initarg :b)))
           (let ((old (make-instance 'pair :a 1)))
             (multiple-value-bind (creation initialization)
                 (make-load-form-saving-slots old)
               (let ((new (eval creation)))
                 ;; EVAL cannot take an instance literal yet, so bind it.
                 (defparameter *rebuilt* new)
                 (eval (subst '*rebuilt* (list 'quote old) initialization :test #'equal))
                 (list (slot-value new 'a) (slot-boundp new 'b))))))",
        "(1 NIL)",
    );
}

#[test]
fn slot_exists_p_accepts_any_object() {
    assert_eval(
        "(list (slot-exists-p 1 'a) (slot-exists-p nil 'a) (slot-exists-p \"s\" 'a))",
        "(NIL NIL NIL)",
    );
}

#[test]
fn change_class_keeps_identity_and_same_named_slots() {
    // CLHS CHANGE-CLASS: shared names keep their values, added slots are
    // initialized, and a method on the update function sees the previous state.
    assert_eval(
        "(progn
           (defclass from () ((a :initarg :a) (b :initarg :b)))
           (defclass to () ((b :initform 0) (c :initform 3)))
           (defvar *previous* nil)
           (defmethod update-instance-for-different-class :before
               ((previous from) (current to) &key)
             (setq *previous* (slot-value previous 'a)))
           (let* ((object (make-instance 'from :a 1 :b 2))
                  (changed (change-class object 'to)))
             (list (eq object changed) (typep object 'to) (slot-exists-p object 'a)
                   (slot-value object 'b) (slot-value object 'c) *previous*)))",
        "(T T NIL 2 3 1)",
    );
}

#[test]
fn class_allocated_slots_are_shared_by_every_instance() {
    assert_eval(
        "(progn
           (defclass counted () ((total :allocation :class :initform 0) (own :initform 0)))
           (let ((first (make-instance 'counted)) (second (make-instance 'counted)))
             (setf (slot-value first 'total) 5)
             (setf (slot-value first 'own) 7)
             (list (slot-value second 'total) (slot-value second 'own))))",
        "(5 0)",
    );
}

#[test]
fn default_initargs_apply_when_not_supplied() {
    // CLHS 7.1.3: a default initarg of a more specific class takes precedence.
    assert_eval(
        "(progn
           (defclass base () ((a :initarg :a) (b :initarg :b))
             (:default-initargs :a 1 :b 2))
           (defclass derived (base) () (:default-initargs :a 10))
           (let ((plain (make-instance 'derived)) (given (make-instance 'derived :a 20)))
             (list (slot-value plain 'a) (slot-value plain 'b) (slot-value given 'a))))",
        "(10 2 20)",
    );
}

#[test]
fn defmethod_rejects_a_lambda_list_that_is_not_congruent() {
    // CLHS 7.6.4.
    assert_eval(
        "(progn
           (defgeneric shaped (x &optional y))
           (list (handler-case (progn (defmethod shaped (x) x) :added) (error () :error))
                 (handler-case (progn (defmethod shaped (x &optional y z) x) :added)
                   (error () :error))
                 (progn (defmethod shaped (x &optional y) x) (shaped 1))))",
        "(:ERROR :ERROR 1)",
    );
}

#[test]
fn a_generic_function_rejects_unknown_keywords() {
    // CLHS 7.6.5.
    assert_eval(
        "(progn
           (defgeneric keyed (x &key a))
           (defmethod keyed (x &key a) a)
           (list (keyed 0 :a 1)
                 (handler-case (keyed 0 :b 1) (program-error () :unknown))
                 (keyed 0 :b 1 :allow-other-keys t)))",
        "(1 :UNKNOWN NIL)",
    );
}

#[test]
fn the_next_method_functions_can_be_passed_as_values() {
    assert_eval(
        "(progn
           (defgeneric chain (x))
           (defmethod chain ((x t)) (list :base x))
           (defmethod chain ((x integer))
             (list (funcall #'next-method-p)
                   (funcall #'call-next-method)
                   (funcall #'call-next-method 9)
                   (funcall (lambda () (call-next-method)))))
           (chain 1))",
        "(T (:BASE 1) (:BASE 9) (:BASE 1))",
    );
}

#[test]
fn defgeneric_rejects_malformed_options() {
    assert_eval(
        "(list (handler-case (eval '(defgeneric a (x y) (:argument-precedence-order x)))
                 (program-error () :error))
               (handler-case (eval '(defgeneric b (x) (:documentation \"a\") (:documentation \"b\")))
                 (program-error () :error))
               (progn (defgeneric c (x y) (:argument-precedence-order y x)) :ok))",
        "(:ERROR :ERROR :OK)",
    );
}

#[test]
fn make_instance_calls_allocate_instance_and_load_forms_skip_shared_slots() {
    assert_eval(
        "(progn
           (defclass counted () ((shared :allocation :class :initform 0) (own :initform 1)))
           (defvar *allocations* 0)
           (defmethod allocate-instance :after ((class standard-class) &rest initargs)
             (setq *allocations* (+ *allocations* 1)))
           (let ((object (make-instance 'counted)))
             (multiple-value-bind (creation initialization)
                 (make-load-form-saving-slots object)
               (list *allocations*
                     (equal initialization
                            (list 'progn
                                  (list 'setf
                                        (list 'slot-value (list 'quote object) (list 'quote 'own))
                                        (list 'quote 1))))))))",
        "(1 T)",
    );
}

#[test]
fn ensure_generic_function_and_change_class_check_their_arguments() {
    assert_eval(
        "(progn
           (ensure-generic-function 'open-ended)
           (defmethod open-ended (x) x)
           (defclass plain () ())
           (list (handler-case (progn (defmethod open-ended (x y) x) :added) (error () :error))
                 (handler-case (progn (ensure-generic-function 'open-ended :lambda-list '(x y)) :changed)
                   (error () :error))
                 (find-method (ensure-generic-function 'empty) nil (list (find-class t)) nil)
                 (handler-case (progn (change-class (make-instance 'plain) 'integer) :changed)
                   (error () :error))
                 (handler-case (progn (change-class (make-condition 'simple-error) 'plain) :changed)
                   (error () :error))))",
        "(:ERROR :ERROR NIL :ERROR :ERROR)",
    );
}

#[test]
fn a_custom_method_combination_still_rejects_unknown_keywords() {
    assert_eval(
        "(progn
           (define-method-combination only nil ((methods *)) (list 'call-method (car methods)))
           (defgeneric keyed (x &key a) (:method-combination only))
           (defmethod keyed (x &key a) a)
           (list (keyed 0 :a 1)
                 (handler-case (keyed 0 :b 1) (program-error () :unknown))))",
        "(1 :UNKNOWN)",
    );
}

#[test]
fn defgeneric_refuses_names_and_lambda_lists_it_cannot_take() {
    // CLHS DEFGENERIC: an ordinary function or a macro name signals an error, and
    // so does a lambda list that a remaining method does not agree with.
    assert_eval(
        "(progn
           (defun ordinary (x) x)
           (defgeneric shaped (x))
           (defmethod shaped (x) x)
           (list (handler-case (progn (eval '(defgeneric ordinary (x))) :defined)
                   (error () :error))
                 (handler-case (progn (eval '(defgeneric when (x))) :defined)
                   (error () :error))
                 (handler-case (progn (eval '(defgeneric shaped (x y))) :defined)
                   (error () :error))))",
        "(:ERROR :ERROR :ERROR)",
    );
}

#[test]
fn a_malformed_defmethod_signals_an_error() {
    assert_eval(
        "(mapcar (lambda (form)
                   (handler-case (progn (eval form) :defined) (error () :error)))
                 '((defmethod)
                   (defmethod broken x)
                   (defmethod . broken)
                   (defmethod (setf . broken) (x) x)
                   (defmethod broken (x . y))
                   (defmethod broken ((x . 1)))
                   (defmethod broken :after)
                   (defmethod broken (x) (car . x))))",
        "(:ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR)",
    );
}

#[test]
fn the_generic_registration_builtins_refuse_names_that_are_not_generic() {
    assert_eval(
        "(progn
           (defun ordinary (x) x)
           (let ((define (intern \"%CLOS-DEFINE-GENERIC\" \"COMMON-LISP\"))
                 (redefine (intern \"%CLOS-REDEFINE-GENERIC\" \"COMMON-LISP\")))
             (mapcar (lambda (builtin name)
                       (handler-case (progn (funcall builtin name '(x)) :registered)
                         (error () :error)))
                     (list define define redefine redefine)
                     '(when never-defined never-defined ordinary))))",
        "(:ERROR :ERROR :ERROR :ERROR)",
    );
}

#[test]
fn method_qualifiers_reads_a_method_object() {
    // CLHS METHOD-QUALIFIERS takes a method.
    assert_eval(
        "(progn
           (defgeneric qualified (x))
           (defmethod qualified :before ((x integer)) x)
           (defmethod qualified (x) x)
           (mapcar #'method-qualifiers
                   (list (find-method #'qualified '(:before) (list (find-class 'integer)))
                         (find-method #'qualified '() (list (find-class t))))))",
        "((:BEFORE) NIL)",
    );
}

#[test]
fn a_superclass_graph_that_c3_rejects_still_has_a_precedence_list() {
    // CLHS 4.3.5 constrains only the local order of each class.
    assert_eval(
        "(progn (defclass a () ()) (defclass b () ())
           (defclass c1 (a) ()) (defclass c2 (b) ())
           (defclass d1 (a) ()) (defclass d2 (b) ())
           (defclass p1 (c1 c2) ()) (defclass p2 (d2 d1) ())
           (defclass z (p1 p2) ())
           (defgeneric order (x))
           (defmethod order ((x t)) nil)
           (defmethod order ((x a)) (cons :a (call-next-method)))
           (defmethod order ((x b)) (cons :b (call-next-method)))
           (order (make-instance 'z)))",
        "(:B :A)",
    );
}

#[test]
fn make_instance_and_change_class_refuse_an_undeclared_initarg() {
    // CLHS 7.1.2: slots and applicable methods declare the valid arguments.
    assert_eval(
        "(progn (defclass plain () ((s :initarg :s)))
           (defclass keyed () ())
           (defmethod initialize-instance :after ((o keyed) &key a) a)
           (mapcar (lambda (form)
                     (handler-case (progn (eval form) :made) (error () :error)))
                   '((make-instance 'plain :s 1)
                     (make-instance 'plain :bogus 1)
                     (make-instance 'plain :bogus 1 :allow-other-keys t)
                     (make-instance 'keyed :a 1)
                     (make-instance 'keyed :bogus 1)
                     (change-class (make-instance 'keyed) 'plain :s 1)
                     (change-class (make-instance 'keyed) 'plain :bogus 1))))",
        "(:MADE :ERROR :MADE :MADE :ERROR :MADE :ERROR)",
    );
}

#[test]
fn an_inherited_initarg_stays_valid_when_a_subclass_redefines_the_slot() {
    // CLHS 7.5.3: the initargs of a slot are those of every class that has it.
    assert_eval(
        "(progn (defclass base () ((s :initarg :s :reader s-of)))
           (defclass derived (base) ((s :initform 0)))
           (defclass renamed (base) ((s :initarg :other)))
           (list (s-of (make-instance 'derived :s 1))
                 (s-of (make-instance 'renamed :s 2))
                 (s-of (make-instance 'renamed :other 3))
                 (s-of (make-instance 'renamed :other 4 :s 5))))",
        "(1 2 3 4)",
    );
}

#[test]
fn a_slot_accepts_each_of_its_initargs() {
    // CLHS DEFCLASS: :INITARG may be given more than once.
    assert_eval(
        "(progn (defclass twice () ((s :initarg :a :initarg :b :reader s-of)))
           (list (s-of (make-instance 'twice :a 1))
                 (s-of (make-instance 'twice :b 2))
                 (s-of (make-instance 'twice :b 3 :a 4))))",
        "(1 2 3)",
    );
}

#[test]
fn make_load_form_saving_slots_rebuilds_a_structure() {
    // CLHS: the function works for any structure object.
    assert_eval(
        "(progn (defstruct saved a b)
           (defvar *copy* nil)
           (multiple-value-bind (creation initialization)
               (make-load-form-saving-slots (make-saved :a 1 :b '(2)))
             (setq *copy* (eval creation))
             (eval (subst '*copy* (second (second initialization)) initialization))
             (list (saved-a *copy*) (saved-b *copy*))))",
        "(1 (2))",
    );
}

#[test]
fn change_class_given_a_name_runs_methods_specialized_on_the_class() {
    // CLHS CHANGE-CLASS: the method on a symbol calls CHANGE-CLASS again.
    assert_eval(
        "(progn (defclass from () ()) (defclass to () ())
           (defvar *seen* nil)
           (defmethod change-class :after ((x from) (new standard-class) &rest r)
             (setf *seen* :seen))
           (change-class (make-instance 'from) 'to)
           *seen*)",
        ":SEEN",
    );
}

#[test]
fn class_name_is_a_generic_function_that_users_extend() {
    // CLHS CLASS-NAME is a standard generic function of one argument.
    assert_eval(
        "(progn (defclass c () ())
           (defmethod class-name ((x c)) :silly)
           (list (class-name (make-instance 'c))
                 (class-name (find-class 'c))
                 (typep #'class-name 'standard-generic-function)
                 (handler-case (eval '(class-name)) (program-error () :rejected))
                 (handler-case (eval '(class-name (find-class 'c) nil))
                   (program-error () :rejected))))",
        "(:SILLY C T :REJECTED :REJECTED)",
    );
}

#[test]
fn an_odd_number_of_initialization_arguments_is_a_program_error() {
    // CLHS 3.5.1.6.
    assert_eval(
        "(progn (defclass c () ((a :initarg :a)))
           (let ((i (make-instance 'c)))
             (mapcar (lambda (f) (handler-case (funcall f) (program-error () :rejected)))
                     (list (lambda () (make-instance 'c :a))
                           (lambda () (initialize-instance i :a))
                           (lambda () (reinitialize-instance i :a))
                           (lambda () (shared-initialize i t :a))
                           (lambda () (change-class i 'c :a))
                           (lambda () (update-instance-for-different-class i i :a))))))",
        "(:REJECTED :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}
