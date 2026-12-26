//! CLOS protocol operations answer or signal as CLHS says.

use ncl_runtime::Runtime;

fn evaluate(runtime: &mut Runtime, source: &str) -> String {
    match runtime.eval(source) {
        Ok(value) => runtime.format_result(value),
        Err(error) => format!("unhandled: {error}"),
    }
}

/// Evaluate every case in one image, in order, and report all mismatches.
fn check(setup: &[&str], cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in setup {
        runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    let actual: Vec<(&str, String)> = cases
        .iter()
        .map(|(form, _)| {
            let source = format!(
                "(handler-case {form} \
                   (unbound-slot () :unbound-slot) \
                   (program-error () :program-error) \
                   (error () :error))"
            );
            (*form, evaluate(&mut runtime, &source))
        })
        .collect();
    let expected: Vec<(&str, String)> = cases
        .iter()
        .map(|(form, value)| (*form, (*value).to_owned()))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn ensure_generic_function_creates_and_updates_generics() {
    check(
        &["(defun ordinary () 1)", "(defgeneric declared (a))"],
        &[
            (
                "(progn (ensure-generic-function 'pair) (defmethod pair (a b) (list a b)) (pair 1 2))",
                "(1 2)",
            ),
            (
                "(progn (ensure-generic-function 'pair :lambda-list '(x y)) (pair 3 4))",
                "(3 4)",
            ),
            (
                "(ensure-generic-function 'pair :lambda-list '(x))",
                ":PROGRAM-ERROR",
            ),
            ("(pair 5 6)", "(5 6)"),
            (
                "(progn (ensure-generic-function '(setf head) :lambda-list '(value place)) \
                        (defmethod (setf head) (value (place cons)) (setf (car place) value)) \
                        (let ((cell (list 1))) (setf (head cell) 9) cell))",
                "(9)",
            ),
            ("(eq (ensure-generic-function 'declared) #'declared)", "T"),
            ("(ensure-generic-function 'ordinary)", ":ERROR"),
            ("(ensure-generic-function 'car)", ":ERROR"),
            ("(ensure-generic-function 'when)", ":PROGRAM-ERROR"),
            ("(ensure-generic-function 42)", ":PROGRAM-ERROR"),
            (
                "(ensure-generic-function 'fresh :lambda-list)",
                ":PROGRAM-ERROR",
            ),
        ],
    );
}

#[test]
fn load_forms_rebuild_instances_and_structures() {
    check(
        &[
            "(defclass saved () ((a :initarg :a) (b :initarg :b) (s :allocation :class :initform 3)))",
            "(defstruct record a)",
            "(defvar *copy*)",
            "(defun rebuild (object &rest options) \
               (multiple-value-bind (creation initialization) \
                   (apply #'make-load-form-saving-slots object options) \
                 (setf (symbol-value '*copy*) (eval creation)) \
                 (eval (subst '*copy* (list 'quote object) initialization :test #'equal)) \
                 (symbol-value '*copy*)))",
        ],
        &[
            (
                "(let ((copy (rebuild (make-instance 'saved :a 1)))) \
                   (list (slot-value copy 'a) (slot-boundp copy 'b)))",
                "(1 NIL)",
            ),
            (
                "(let ((copy (rebuild (make-instance 'saved :a 1 :b 2) :slot-names '(b)))) \
                   (list (slot-boundp copy 'a) (slot-value copy 'b)))",
                "(NIL 2)",
            ),
            ("(record-a (rebuild (make-record :a 7)))", "7"),
            (
                "(make-load-form-saving-slots (make-record) :slot-names '(a))",
                "(COMMON-LISP::%STRUCTURE-MAKE 1 NIL)",
            ),
            ("(make-load-form-saving-slots 5)", ":ERROR"),
            (
                "(make-load-form-saving-slots (make-instance 'saved) :slot-names)",
                ":PROGRAM-ERROR",
            ),
            (
                "(slot-boundp (allocate-instance (find-class 'saved)) 'a)",
                "NIL",
            ),
            ("(allocate-instance (find-class 'integer))", ":ERROR"),
            ("(allocate-instance 42)", ":ERROR"),
        ],
    );
}

#[test]
fn slot_and_instance_operations_reject_what_they_cannot_act_on() {
    check(
        &["(defclass cell () ((a :initarg :a)))"],
        &[
            ("(slot-value 5 'a)", ":ERROR"),
            ("(setf (slot-value 5 'a) 1)", ":ERROR"),
            ("(slot-boundp 5 'a)", ":ERROR"),
            ("(slot-makunbound 5 'a)", ":ERROR"),
            ("(slot-exists-p 5 'a)", "NIL"),
            ("(slot-value (make-instance 'cell) 'a)", ":UNBOUND-SLOT"),
            ("(slot-value (make-instance 'cell) 'missing)", ":ERROR"),
            ("(make-instance 5)", ":ERROR"),
            ("(make-instance 'no-such-class)", ":ERROR"),
            ("(initialize-instance 5)", ":ERROR"),
            ("(reinitialize-instance 5)", ":ERROR"),
            ("(shared-initialize 5 t)", ":ERROR"),
            ("(change-class 5 'cell)", ":ERROR"),
            ("(change-class (make-instance 'cell) 5)", ":ERROR"),
            ("(change-class (make-instance 'cell) 'integer)", ":ERROR"),
            ("(make-instance 'cell :other 1)", ":PROGRAM-ERROR"),
            (
                "(slot-value (make-instance 'cell :a 1 :other 2 :allow-other-keys t) 'a)",
                "1",
            ),
            ("(make-instance 'cell :a)", ":PROGRAM-ERROR"),
        ],
    );
}

#[test]
fn method_protocol_moves_methods_between_generics() {
    check(
        &[
            "(defgeneric source (x))",
            "(defmethod source ((x integer)) (1+ x))",
            "(defvar *method* (find-method #'source nil (list (find-class 'integer))))",
        ],
        &[
            (
                "(progn (remove-method #'source *method*) \
                        (add-method #'source *method*) \
                        (source 1))",
                "2",
            ),
            (
                "(progn (remove-method #'source *method*) \
                        (ensure-generic-function 'target) \
                        (add-method #'target *method*) \
                        (target 2))",
                "3",
            ),
            ("(add-method #'car *method*)", ":ERROR"),
            ("(add-method #'source 5)", ":ERROR"),
            ("(remove-method #'car *method*)", ":ERROR"),
            ("(find-method #'car nil nil)", ":ERROR"),
            ("(find-method 5 nil nil)", ":ERROR"),
            ("(compute-applicable-methods #'car '(1))", ":ERROR"),
        ],
    );
}

#[test]
fn generic_lambda_lists_are_checked() {
    check(
        &[
            "(defgeneric keyed (&key a))",
            "(defmethod keyed (&key a) a)",
            "(defgeneric defaulted (a &optional b))",
            "(defmethod defaulted (a &optional (b 2) &aux (c 3)) (list a b c))",
        ],
        &[
            ("(keyed :b 1)", ":PROGRAM-ERROR"),
            ("(keyed :a)", ":PROGRAM-ERROR"),
            ("(keyed :b 1 :allow-other-keys t)", "NIL"),
            ("(defaulted 1)", "(1 2 3)"),
            (
                "(progn (defmethod implicit (a &optional (b 2) &aux (c b)) (list a c)) (implicit 1))",
                "(1 2)",
            ),
            (
                "(progn (defmethod keys (a &key (k 1) &aux (z k)) (list a z)) (keys 0 :k 5))",
                "(0 5)",
            ),
            (
                "(progn (defmethod open-keys (&rest r &key k &allow-other-keys) (list k (length r))) \
                        (open-keys :other 1))",
                "(NIL 2)",
            ),
        ],
    );
}

#[test]
fn defclass_checks_its_slot_and_class_options() {
    check(
        &[],
        &[
            (
                "(progn (defclass documented () \
                          ((a :allocation :instance :documentation \"a\" :type integer :initform 4)) \
                          (:documentation \"d\")) \
                        (slot-value (make-instance 'documented) 'a))",
                "4",
            ),
            ("(defclass twice () (a a))", ":PROGRAM-ERROR"),
            (
                "(defclass two-forms () ((a :initform 1 :initform 2)))",
                ":PROGRAM-ERROR",
            ),
            ("(defclass unknown () ((a :bogus 1)))", ":PROGRAM-ERROR"),
            (
                "(defclass defaults () () (:default-initargs :a 1 :a 2))",
                ":PROGRAM-ERROR",
            ),
        ],
    );
}

#[test]
fn class_of_answers_a_class_the_object_belongs_to() {
    check(
        &[
            "(defclass plain () ())",
            "(defstruct shape)",
            "(defgeneric visible (x))",
        ],
        &[
            (
                "(remove-if (lambda (x) (typep x (class-of x))) \
                   (list nil t 1 (expt 2 100) 1/2 1.5d0 #c(1 2) #\\a \"s\" (vector 1) '(1) 'a \
                         (make-array 3 :element-type 'bit) \
                         (make-array '(2 2) :element-type 'bit) \
                         (make-array '(2 2)) \
                         (make-array 3 :adjustable t) \
                         (make-hash-table) *package* *readtable* *standard-output* \
                         (make-string-output-stream) \
                         (make-two-way-stream *standard-input* *standard-output*) \
                         #'car (lambda () 1) #'visible (make-shape) (make-instance 'plain)))",
                "NIL",
            ),
            (
                "(mapcar (lambda (name metaclass) \
                           (eq (class-of (find-class name)) (find-class metaclass))) \
                         '(plain shape integer) \
                         '(standard-class structure-class built-in-class))",
                "(T T T)",
            ),
            (
                "(eq (class-of #'visible) (find-class 'standard-generic-function))",
                "T",
            ),
        ],
    );
}

#[test]
fn metaobject_readers_describe_classes() {
    check(
        &[
            "(defclass left () ())",
            "(defclass right () ())",
            "(defclass both (left right) ((a :initarg :a)))",
        ],
        &[
            (
                "(length (ncl-mop:class-direct-superclasses (find-class 'both)))",
                "2",
            ),
            (
                "(length (ncl-mop:class-direct-superclasses (find-class 't)))",
                "0",
            ),
            (
                "(ncl-mop:slot-value-using-class (find-class 'left) (make-instance 'both :a 1) 0)",
                ":ERROR",
            ),
        ],
    );
}

#[test]
fn malformed_method_definitions_are_rejected_when_expanded() {
    let cases = [
        "(defmethod m)",
        "(defmethod m 5)",
        "(defmethod m (x . 1))",
        "(defmethod m (x) . 3)",
        "(defmethod m ((x . 1)) x)",
        "(defmethod m ((x integer . 1)) x)",
        "(defmethod m ((x (eql . 1))) x)",
        "(defmethod m (x &key . 1))",
        "(defmethod m :around . 1)",
        "(defmethod (setf) (x))",
    ]
    .map(|form| format!("(macroexpand-1 '{form})"));
    let cases = cases.each_ref().map(|form| (form.as_str(), ":ERROR"));
    check(&[], &cases);
}

#[test]
fn string_qualifiers_are_compared_by_their_characters() {
    check(
        &[
            "(defgeneric tagged (x))",
            "(defmethod tagged \"ab\" ((x integer)) x)",
            "(defun tagged-method (qualifier) \
               (find-method #'tagged (list qualifier) (list (find-class 'integer)) nil))",
        ],
        &[
            ("(if (tagged-method \"ab\") t nil)", "T"),
            ("(tagged-method \"ax\")", "NIL"),
            ("(tagged-method \"a\")", "NIL"),
        ],
    );
}

#[test]
fn definitions_reached_by_less_common_options() {
    check(
        &["(defgeneric source (x))"],
        &[
            (
                "(progn (setf (fdefinition 'alias) #'source) (defgeneric alias (x)))",
                ":PROGRAM-ERROR",
            ),
            (
                "(progn (defgeneric ranked (a b &optional c) (:argument-precedence-order b a)) \
                        (defmethod ranked (a b &optional c) (list a b c)) \
                        (ranked 1 2))",
                "(1 2 NIL)",
            ),
            ("(defclass stray () () 5)", ":PROGRAM-ERROR"),
            (
                "(progn (defclass unnamed () ((a :initarg nil :initform 2))) \
                        (slot-value (make-instance 'unnamed) 'a))",
                "2",
            ),
        ],
    );
}
