//! Standard generic functions of `COMMON-LISP` whose first methods are Rust
//! builtins: MAKE-LOAD-FORM, FUNCTION-KEYWORDS, NO-NEXT-METHOD, DOCUMENTATION,
//! PRINT-OBJECT, UPDATE-INSTANCE-FOR-REDEFINED-CLASS and the SETF functions of
//! CLASS-NAME and DOCUMENTATION.

use ncl_runtime::Runtime;

fn check(setup: &[&str], form: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in setup {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form} failed: {error}"));
    }
    let value = runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form} failed: {error}"));
    assert_eq!(runtime.format_result(value), expected, "{form}");
}

const OBJECTS: &str = "(progn \
    (defclass ncl-plain () ()) \
    (defstruct ncl-record) \
    (define-condition ncl-notice (condition) ()))";

#[test]
fn the_functions_are_standard_generic_functions() {
    check(
        &[],
        "(mapcar (lambda (function) (if (typep function 'standard-generic-function) t nil)) \
                 (list #'make-load-form #'function-keywords #'no-next-method #'documentation \
                       #'print-object #'update-instance-for-redefined-class \
                       #'(setf class-name) #'(setf documentation)))",
        "(T T T T T T T T)",
    );
}

#[test]
fn all_standard_generic_functions_exist_at_startup() {
    check(
        &[],
        "(remove-if (lambda (name) \
                      (and (fboundp name) \
                           (typep (symbol-function name) 'generic-function) \
                           (typep (symbol-function name) 'standard-generic-function))) \
                    '(add-method allocate-instance change-class class-name \
                      compute-applicable-methods describe-object documentation find-method \
                      function-keywords initialize-instance make-instance \
                      make-instances-obsolete make-load-form method-qualifiers \
                      no-applicable-method no-next-method print-object \
                      reinitialize-instance remove-method shared-initialize slot-missing \
                      slot-unbound update-instance-for-different-class \
                      update-instance-for-redefined-class))",
        "NIL",
    );
}

#[test]
fn standard_generic_function_specializers_select_make_instance() {
    check(
        &[
            "(defgeneric ncl-gf-type-test (object))",
            "(defmethod ncl-gf-type-test ((object t)) 3)",
            "(defmethod ncl-gf-type-test ((object function)) 2)",
            "(defmethod ncl-gf-type-test ((object generic-function)) 1)",
        ],
        "(multiple-value-list (values (ncl-gf-type-test #'make-instance) \
                                     (ncl-gf-type-test #'cons) \
                                     (ncl-gf-type-test 'symbol)))",
        "(1 2 3)",
    );
    check(
        &[
            "(defgeneric ncl-standard-gf-type-test (object))",
            "(defmethod ncl-standard-gf-type-test ((object t)) 3)",
            "(defmethod ncl-standard-gf-type-test ((object function)) 2)",
            "(defmethod ncl-standard-gf-type-test ((object standard-generic-function)) 1)",
        ],
        "(multiple-value-list (values (ncl-standard-gf-type-test #'make-instance) \
                                     (ncl-standard-gf-type-test #'cons) \
                                     (ncl-standard-gf-type-test 'symbol)))",
        "(1 2 3)",
    );
}

#[test]
fn startup_methods_have_the_expected_specializers() {
    check(
        &[],
        "(mapcar (lambda (entry) \
                   (not (null (find-method (symbol-function (first entry)) nil \
                                  (mapcar #'find-class (rest entry)) nil)))) \
                 '((make-instance symbol) (make-instance standard-class) \
                   (make-instance ncl-mop::condition-class) \
                   (allocate-instance standard-class) (allocate-instance structure-class) \
                   (initialize-instance standard-object) (reinitialize-instance standard-object) \
                   (shared-initialize standard-object t) \
                   (initialize-instance condition) (reinitialize-instance condition) \
                   (shared-initialize condition t) (change-class t symbol) \
                   (change-class standard-object standard-class) \
                   (update-instance-for-different-class standard-object standard-object) \
                   (make-instances-obsolete symbol) (make-instances-obsolete standard-class) \
                   (add-method standard-generic-function method) \
                   (remove-method standard-generic-function t) \
                   (compute-applicable-methods standard-generic-function t) \
                   (find-method standard-generic-function t t) (method-qualifiers standard-method)))",
        "(T T T T T T T T T T T T T T T T T T T T T)",
    );
}

#[test]
fn distinct_default_specializers_have_distinct_unqualified_methods() {
    check(
        &[],
        "(let ((by-name (find-method #'make-instance nil (list (find-class 'symbol)))) \
               (by-class (find-method #'make-instance nil (list (find-class 'standard-class))))) \
           (and (not (eq by-name by-class)) (null (method-qualifiers by-name)) \
                (null (method-qualifiers by-class))))",
        "T",
    );
}

#[test]
fn find_method_agrees_with_applicable_startup_methods() {
    check(
        &[],
        "(let* ((class (find-class 'standard-object)) \
                (symbol-method (find-method #'make-instance nil (list (find-class 'symbol)))) \
                (class-method (find-method #'make-instance nil (list (find-class 'standard-class))))) \
           (and (member symbol-method (compute-applicable-methods #'make-instance '(standard-object))) \
                (member class-method (compute-applicable-methods #'make-instance (list class))) t))",
        "T",
    );
}

#[test]
fn saved_make_instance_dispatches_again_after_resolving_a_name() {
    check(
        &[
            "(defclass ncl-saved-instance () ())",
            "(defparameter *ncl-saved-make-instance* #'make-instance)",
            "(defparameter *ncl-saved-called* nil)",
            "(defmethod make-instance :around ((class (eql (find-class 'ncl-saved-instance))) &rest args) \
               (setq *ncl-saved-called* t) (call-next-method))",
        ],
        "(let ((object (funcall *ncl-saved-make-instance* 'ncl-saved-instance))) \
           (list (eq *ncl-saved-make-instance* #'make-instance) *ncl-saved-called* \
                 (typep object 'ncl-saved-instance)))",
        "(T T T)",
    );
}

#[test]
fn mop_make_instance_uses_the_current_standard_generic_function() {
    check(
        &[
            "(defclass ncl-mop-instance-test () ())",
            "(defparameter *ncl-mop-instance-called* nil)",
            "(defmethod make-instance :around ((class (eql (find-class 'ncl-mop-instance-test))) &rest args) \
               (setq *ncl-mop-instance-called* t) (call-next-method))",
        ],
        "(let ((object (ncl-mop::make-instance 'ncl-mop-instance-test))) \
           (list *ncl-mop-instance-called* (typep object 'ncl-mop-instance-test)))",
        "(T T)",
    );
}

#[test]
fn change_class_preserves_shared_slots_and_calls_the_update_method() {
    check(
        &[
            "(defclass ncl-change-old () ((shared :initarg :shared)))",
            "(defclass ncl-change-new () ((shared :initarg :shared) (added :initarg :added)))",
            "(defparameter *ncl-change-previous* nil)",
            "(defmethod update-instance-for-different-class :after \
                ((previous ncl-change-old) (current ncl-change-new) &rest args) \
               (setq *ncl-change-previous* (slot-value previous 'shared)))",
        ],
        "(let* ((object (make-instance 'ncl-change-old :shared 17)) \
                 (result (change-class object 'ncl-change-new :added 29))) \
           (list (eq result object) (slot-value object 'shared) \
                 (slot-value object 'added) *ncl-change-previous*))",
        "(T 17 29 17)",
    );
}

#[test]
fn applicable_reinitialization_method_can_accept_other_keys() {
    check(
        &[
            "(defclass ncl-reinit-permits-extra () ())",
            "(defclass ncl-reinit-refuses-extra () ())",
            "(defparameter *ncl-reinit-extra-called* nil)",
            "(defmethod reinitialize-instance :after \
                ((object ncl-reinit-permits-extra) &rest args &key &allow-other-keys) \
               (setq *ncl-reinit-extra-called* t))",
        ],
        "(let ((object (make-instance 'ncl-reinit-permits-extra))) \
           (list (eq (reinitialize-instance object :extra 42) object) \
                 *ncl-reinit-extra-called* \
                 (handler-case \
                     (progn (reinitialize-instance (make-instance 'ncl-reinit-refuses-extra) :extra 42) nil) \
                   (program-error () t))))",
        "(T T T)",
    );
}

#[test]
fn find_method_default_distinguishes_omitted_errorp_from_nil() {
    check(
        &[],
        "(list (null (find-method #'make-instance nil (list (find-class 'integer)) nil)) \
               (handler-case \
                   (progn (find-method #'make-instance nil (list (find-class 'integer))) nil) \
                 (error () t)))",
        "(T T)",
    );
}

#[test]
fn missing_applicable_method_signals_a_condition() {
    check(
        &[],
        "(handler-case (progn (make-instance 1) nil) (error () t))",
        "T",
    );
}

#[test]
fn no_applicable_method_receives_the_generic_function() {
    check(
        &[],
        "(handler-case (progn (make-instance 1) nil) \
           (simple-error (condition) \
             (eq (first (simple-condition-format-arguments condition)) #'make-instance)))",
        "T",
    );
}

#[test]
fn every_standard_generic_function_is_defined_and_has_documentation_or_none() {
    check(
        &[],
        "(mapcan (lambda (name) \
                   (let ((text (documentation (symbol-function name) t))) \
                     (if (or (null text) (stringp text)) nil (list name)))) \
                 '(add-method allocate-instance change-class class-name \
                   compute-applicable-methods describe-object documentation find-method \
                   function-keywords initialize-instance make-instance \
                   make-instances-obsolete make-load-form method-qualifiers \
                   no-applicable-method no-next-method print-object \
                   reinitialize-instance remove-method shared-initialize slot-missing \
                   slot-unbound update-instance-for-different-class \
                   update-instance-for-redefined-class))",
        "NIL",
    );
}

#[test]
fn no_next_method_signals_an_error_about_the_method() {
    check(
        &["(defgeneric ncl-lonely (x) (:method ((x integer)) x))"],
        "(let ((method (find-method #'ncl-lonely nil (list (find-class 'integer))))) \
           (handler-case (no-next-method #'ncl-lonely method 1) \
             (simple-error (condition) \
               (list (eq method (first (simple-condition-format-arguments condition))) \
                     (eq #'ncl-lonely \
                         (second (simple-condition-format-arguments condition)))))))",
        "(T T)",
    );
}

#[test]
fn no_next_method_takes_user_methods() {
    check(
        &[
            "(defgeneric ncl-lonely (x) (:method ((x integer)) x))",
            "(defmethod no-next-method \
                 ((function (eql #'ncl-lonely)) method &rest arguments) \
               (declare (ignore method)) arguments)",
        ],
        "(no-next-method #'ncl-lonely \
           (find-method #'ncl-lonely nil (list (find-class 'integer))) 1 2)",
        "(1 2)",
    );
}

#[test]
fn make_load_form_has_methods_that_signal_an_error() {
    check(
        &[OBJECTS],
        "(mapcar (lambda (object) \
                   (list (length (compute-applicable-methods #'make-load-form (list object))) \
                         (length (compute-applicable-methods #'make-load-form (list object nil))) \
                         (handler-case (make-load-form object) (error () 'signaled)))) \
                 (list (make-instance 'ncl-plain) (make-ncl-record) (make-condition 'ncl-notice)))",
        "((1 1 SIGNALED) (1 1 SIGNALED) (1 1 SIGNALED))",
    );
}

#[test]
fn make_load_form_finds_a_named_class_again() {
    check(
        &[OBJECTS],
        "(mapcar (lambda (name) (eq (find-class name) (eval (make-load-form (find-class name))))) \
                 '(ncl-plain ncl-record ncl-notice integer standard-object))",
        "(T T T T T)",
    );
}

#[test]
fn make_load_form_rejects_a_class_without_a_proper_name() {
    check(
        &[OBJECTS],
        "(let ((class (find-class 'ncl-plain))) \
           (setf (find-class 'ncl-plain) nil) \
           (handler-case (make-load-form class) (error () 'signaled)))",
        "SIGNALED",
    );
}

#[test]
fn make_load_form_takes_user_methods() {
    check(
        &[
            OBJECTS,
            "(defmethod make-load-form ((object ncl-plain) &optional environment) \
               (declare (ignore environment)) '(make-instance 'ncl-plain))",
        ],
        "(typep (eval (make-load-form (make-instance 'ncl-plain))) 'ncl-plain)",
        "T",
    );
}

#[test]
fn function_keywords_reads_the_lambda_list_of_the_method() {
    check(
        &["(defgeneric ncl-keyed (x &key &allow-other-keys))"],
        "(list (multiple-value-list (function-keywords \
                 (defmethod ncl-keyed ((x integer) &key a (b 1) ((:c d) 2 d-p)) \
                   (list a b d d-p)))) \
               (multiple-value-list (function-keywords \
                 (defmethod ncl-keyed ((x symbol) &key a &allow-other-keys) a))) \
               (multiple-value-list (function-keywords \
                 (defmethod ncl-keyed ((x string) &rest rest) rest))))",
        "(((:A :B :C) NIL) ((:A) T) (NIL NIL))",
    );
}

#[test]
fn setf_class_name_takes_user_methods_and_renames_classes() {
    check(
        &[
            OBJECTS,
            "(defclass ncl-labelled () ((label :initform nil :accessor ncl-label)))",
            "(defmethod (setf class-name) (name (object ncl-labelled)) \
               (setf (ncl-label object) name))",
        ],
        "(let ((class (find-class 'ncl-plain)) (object (make-instance 'ncl-labelled))) \
           (list (setf (class-name class) 'ncl-renamed) (class-name class) \
                 (funcall #'(setf class-name) 'ncl-again class) (class-name class) \
                 (setf (class-name object) 'tag) (ncl-label object)))",
        "(NCL-RENAMED NCL-RENAMED NCL-AGAIN NCL-AGAIN TAG TAG)",
    );
}

#[test]
fn documentation_takes_user_methods() {
    check(
        &[
            "(defclass ncl-documented () ((text :initform nil)))",
            "(defmethod documentation ((object ncl-documented) (type (eql t))) \
               (slot-value object 'text))",
            "(defmethod (setf documentation) \
                 ((text string) (object ncl-documented) (type (eql t))) \
               (setf (slot-value object 'text) text))",
        ],
        "(let ((object (make-instance 'ncl-documented))) \
           (list (documentation object t) (setf (documentation object t) \"text\") \
                 (documentation object t)))",
        "(NIL \"text\" \"text\")",
    );
}

#[test]
fn documentation_keeps_its_first_methods() {
    check(
        &[
            "(defun ncl-described () nil)",
            "(setf (documentation 'ncl-described 'function) \"first\")",
        ],
        "(list (documentation 'ncl-described 'function) \
               (setf (documentation 'ncl-described 'function) \"second\") \
               (documentation 'ncl-described 'function) \
               (funcall #'(setf documentation) \"third\" 'ncl-described 'function) \
               (documentation #'ncl-described 'function))",
        "(\"first\" \"second\" \"second\" \"third\" \"third\")",
    );
}

#[test]
fn print_object_writes_like_the_printer() {
    check(
        &["(defstruct ncl-pair left)"],
        "(mapcar (lambda (object) \
                   (string= (with-output-to-string (stream) (print-object object stream)) \
                            (with-output-to-string (stream) (write object :stream stream)))) \
                 (list 1 \"text\" 'symbol '(1 \"a\") (make-ncl-pair :left 2)))",
        "(T T T T T)",
    );
}

#[test]
fn a_user_print_object_method_reaches_the_next_method() {
    check(
        &[
            "(defstruct ncl-pair left)",
            "(defmethod print-object ((object ncl-pair) stream) \
               (write-string \"<\" stream) (call-next-method) (write-string \">\" stream) object)",
        ],
        "(let ((text (with-output-to-string (stream) (prin1 (make-ncl-pair :left 2) stream)))) \
           (list (char text 0) (char text 1) (char text (1- (length text)))))",
        "(#\\< #\\# #\\>)",
    );
}

const ACCOUNT: &str = "(defclass ncl-account () \
    ((owner :initarg :owner :initform 'nobody) (balance :initarg :balance :initform 0)))";

#[test]
fn update_instance_for_redefined_class_initializes_the_added_slots() {
    check(
        &[ACCOUNT],
        "(let ((account (allocate-instance (find-class 'ncl-account)))) \
           (update-instance-for-redefined-class account '(balance) nil nil) \
           (list (slot-boundp account 'owner) (slot-value account 'balance) \
                 (progn (update-instance-for-redefined-class \
                          account nil nil nil :owner 'somebody) \
                        (slot-value account 'owner))))",
        "(NIL 0 SOMEBODY)",
    );
}

#[test]
fn update_instance_for_redefined_class_rejects_unknown_initargs() {
    check(
        &[ACCOUNT],
        "(let ((account (allocate-instance (find-class 'ncl-account)))) \
           (handler-case \
             (progn (update-instance-for-redefined-class account nil nil nil :unknown 1) nil) \
             (program-error () t)))",
        "T",
    );
}

#[test]
fn update_instance_for_redefined_class_takes_user_methods() {
    check(
        &[
            ACCOUNT,
            "(defmethod update-instance-for-redefined-class :after \
                 ((object ncl-account) added discarded property-list &rest initargs) \
               (declare (ignore added discarded initargs)) \
               (setf (slot-value object 'owner) (getf property-list 'holder)))",
        ],
        "(let ((account (make-instance 'ncl-account))) \
           (update-instance-for-redefined-class account nil '(holder) '(holder last)) \
           (slot-value account 'owner))",
        "LAST",
    );
}

#[test]
fn print_object_calls_the_structure_print_function() {
    check(
        &[
            "(defun ncl-show (object stream depth) \
               (declare (ignore object depth)) (write-string \"shown\" stream))",
            "(defstruct (ncl-shown (:print-function ncl-show)))",
        ],
        "(with-output-to-string (stream) (print-object (make-ncl-shown) stream))",
        "\"shown\"",
    );
}

#[test]
fn print_object_passes_on_the_error_of_a_structure_print_function() {
    check(
        &[
            "(defun ncl-fail (object stream depth) \
               (declare (ignore object stream depth)) (error \"broken\"))",
            "(defstruct (ncl-broken (:print-function ncl-fail)))",
        ],
        "(handler-case \
             (with-output-to-string (stream) (print-object (make-ncl-broken) stream)) \
           (simple-error () 'signaled))",
        "SIGNALED",
    );
}

#[test]
fn print_object_signals_an_unreadable_object() {
    check(
        &[],
        "(handler-case \
             (with-output-to-string (stream) \
               (let ((*print-readably* t)) (print-object #'car stream))) \
           (print-not-readable () 'signaled))",
        "SIGNALED",
    );
}
