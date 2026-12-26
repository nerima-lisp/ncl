//! CLHS 7.1.2: the methods applicable to an instance decide which
//! initialization arguments are valid, also when they name one instance.

use ncl_runtime::Runtime;

/// `ALLOCATE-INSTANCE` returns the objects of `*POOL*` before it makes new ones.
const SETUP: [&str; 7] = [
    "(defclass pooled () ((a :initarg :a)))",
    "(defclass elsewhere () ((a :initarg :a)))",
    "(defvar *seen* nil)",
    "(defvar *pool* nil)",
    "(defvar *named* (make-instance 'pooled))",
    "(defvar *other* (make-instance 'pooled))",
    "(defmethod allocate-instance ((class (eql (find-class 'pooled))) &rest initargs) \
       (if *pool* (pop *pool*) (call-next-method)))",
];

const INITIALIZE_NAMED: &str = "(defmethod initialize-instance :after ((object (eql *named*)) &key extra) \
       (setf *seen* extra))";

const SHARED_INITIALIZE_NAMED: &str = "(defmethod shared-initialize :after ((object (eql *named*)) slots &key extra) \
       (setf *seen* extra))";

const NAMED_ACCEPTS_EXTRA: (&str, &str) = (
    "(progn (setf *pool* (list *named*) *seen* nil) \
            (list (eq (make-instance 'pooled :extra 2) *named*) *seen*))",
    "(T 2)",
);

const OTHER_ACCEPTS_SLOT: (&str, &str) = (
    "(progn (setf *pool* (list *other*)) \
            (let ((made (make-instance 'pooled :a 1))) \
              (list (eq made *other*) (slot-value made 'a))))",
    "(T 1)",
);

const OTHER_REFUSES_EXTRA: (&str, &str) = (
    "(progn (setf *pool* (list *other*)) (make-instance 'pooled :extra 3))",
    ":PROGRAM-ERROR",
);

/// Evaluates `definitions` and then every case in one image, in order.
fn check(definitions: &[&str], cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in SETUP.iter().chain(definitions) {
        runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    for (form, expected) in cases {
        let source =
            format!("(handler-case {form} (program-error () :program-error) (error () :error))");
        let actual = match runtime.eval(&source) {
            Ok(value) => runtime.format_result(value),
            Err(error) => format!("unhandled: {error}"),
        };
        assert_eq!(actual, *expected, "{form}");
    }
}

#[test]
fn an_initialize_instance_method_of_one_instance_adds_its_keys() {
    check(
        &[INITIALIZE_NAMED],
        &[OTHER_ACCEPTS_SLOT, NAMED_ACCEPTS_EXTRA, OTHER_ACCEPTS_SLOT],
    );
}

#[test]
fn a_shared_initialize_method_of_one_instance_adds_its_keys() {
    check(
        &[SHARED_INITIALIZE_NAMED],
        &[OTHER_ACCEPTS_SLOT, NAMED_ACCEPTS_EXTRA, OTHER_ACCEPTS_SLOT],
    );
}

#[test]
fn the_keys_of_one_instance_are_refused_for_another() {
    for definition in [INITIALIZE_NAMED, SHARED_INITIALIZE_NAMED] {
        check(
            &[definition],
            &[
                NAMED_ACCEPTS_EXTRA,
                OTHER_REFUSES_EXTRA,
                NAMED_ACCEPTS_EXTRA,
            ],
        );
    }
}

#[test]
fn an_instance_that_changes_its_class_keeps_the_keys_of_its_methods() {
    check(
        &[
            "(setf *named* (make-instance 'elsewhere))",
            INITIALIZE_NAMED,
        ],
        &[
            OTHER_ACCEPTS_SLOT,
            ("(eq (change-class *named* 'pooled) *named*)", "T"),
            NAMED_ACCEPTS_EXTRA,
            OTHER_REFUSES_EXTRA,
        ],
    );
}

#[test]
fn reinitialize_instance_separates_the_keys_of_one_instance() {
    let reinitialize = "(defmethod reinitialize-instance :after ((object (eql *named*)) &key extra) \
         (setf *seen* extra))";
    for definition in [reinitialize, SHARED_INITIALIZE_NAMED] {
        check(
            &[definition],
            &[
                ("(slot-value (reinitialize-instance *other* :a 1) 'a)", "1"),
                ("(eq (reinitialize-instance *named* :extra 2) *named*)", "T"),
                ("*seen*", "2"),
                ("(reinitialize-instance *other* :extra 3)", ":PROGRAM-ERROR"),
                ("*seen*", "2"),
            ],
        );
    }
}

#[test]
fn reinitialize_instance_calls_the_applicable_shared_initialize_after_method() {
    check(
        &[SHARED_INITIALIZE_NAMED],
        &[
            (
                "(progn (setf *seen* nil) (reinitialize-instance *other* :a 1) *seen*)",
                "NIL",
            ),
            (
                "(progn (setf *seen* nil) (list (eq (reinitialize-instance *named* :extra 2) *named*) *seen*))",
                "(T 2)",
            ),
            (
                "(progn (setf *seen* nil) (reinitialize-instance *other* :a 3) *seen*)",
                "NIL",
            ),
        ],
    );
}

#[test]
fn allocation_after_method_can_add_an_initialization_keyword() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(defparameter *after-allocation-value* nil)",
        "(defclass ncl-after-allocation () ())",
        "(defmethod allocate-instance :after \
             ((class (eql (find-class 'ncl-after-allocation))) &rest args) \
           (declare (ignore args)) \
           (eval '(defmethod initialize-instance :after ((object ncl-after-allocation) &key extra) \
                    (setq *after-allocation-value* extra))))",
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
    }
    let result = runtime
        .eval(
            "(progn (make-instance 'ncl-after-allocation :extra 23) \
                                *after-allocation-value*)",
        )
        .unwrap_or_else(|error| panic!("allocation method: {error}"));
    assert_eq!(runtime.format_result(result), "23");
}
