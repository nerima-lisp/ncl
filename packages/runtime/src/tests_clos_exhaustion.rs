//! CLOS operations report an exhausted heap and succeed once space is returned.

use super::Runtime;
use ncl_object::HeapRootedWord;

/// Words of the filler blocks, largest first so the last ones returned are the smallest.
pub const FILLERS: [usize; 5] = [65_536, 4_096, 256, 16, 2];
/// Small blocks held back so the returned space grows in fine steps.
pub const STEPS: usize = 512;

pub fn fill(runtime: &mut Runtime, size: usize, limit: usize, held: &mut Vec<HeapRootedWord>) {
    for _ in 0..limit {
        let Ok(block) = ncl_object::allocate(&mut runtime.context, &runtime.object, 0x7f, size)
        else {
            return;
        };
        let block = HeapRootedWord::new(&runtime.context, block)
            .unwrap_or_else(|error| panic!("filler root: {error}"));
        held.push(block);
    }
}

/// Define `operation`, exhaust the heap, and return one block at a time until
/// the operation answers `expected`.
fn recovers(setup: &str, operation: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [setup, &format!("(defun operation () {operation})")] {
        runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    let mut steps = Vec::new();
    fill(&mut runtime, 8, STEPS, &mut steps);
    let mut rest = Vec::new();
    for size in FILLERS {
        fill(&mut runtime, size, usize::MAX, &mut rest);
    }
    let mut failures = 0_usize;
    loop {
        let error = match runtime.eval("(operation)") {
            Ok(value) => {
                assert_eq!(runtime.format_result(value), expected, "{operation}");
                break;
            }
            Err(super::RuntimeError::Read(error)) => {
                panic!("reader failed before {operation}: {error}")
            }
            Err(error) => error.to_string(),
        };
        failures += 1;
        let returned = steps.pop().or_else(|| rest.pop());
        assert!(returned.is_some(), "{operation} never recovered: {error}");
        drop(returned);
        runtime
            .context
            .collect(true)
            .unwrap_or_else(|error| panic!("collect: {error}"));
    }
    assert!(failures > 0, "{operation} never saw an exhausted heap");
}

#[test]
fn allocate_instance_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'allocate-instance (find-class 'point)))",
        "(slot-boundp *answer* 'x)",
        "NIL",
    )
}

#[test]
fn make_instance_default_initargs_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass d () ((x :initarg :x :reader dx)) (:default-initargs :x 7))"],
        "(list (list 'make-instance (find-class 'd)))",
        "(dx *answer*)",
        "7",
    )
}

#[test]
fn shared_initialize_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(let ((calls nil)) (dotimes (i 600 calls) (push (list 'shared-initialize (allocate-instance (find-class 'point)) t :y 2) calls)))",
        "(slot-value *answer* 'y)",
        "2",
    )
}

#[test]
fn reinitialize_instance_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(let ((calls nil)) (dotimes (i 600 calls) (push (list 'reinitialize-instance (make-instance 'point) :x 5) calls)))",
        "(point-x *answer*)",
        "5",
    )
}

#[test]
fn change_class_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &[
            "(progn (defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y))) (defclass other () ((x :initarg :x) (z :initform 3))))",
        ],
        "(let ((calls nil)) (dotimes (i 600 calls) (push (list 'change-class (make-instance 'point :x 4) 'other) calls)))",
        "(list (slot-value *answer* 'x) (slot-value *answer* 'z))",
        "(4 3)",
    )
}

#[test]
fn shared_slots_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &[
            "(progn (defclass s () ((n :allocation :class :initform 9) (m :initform 1))) (defclass s2 () ((n :allocation :class) (k :initform 2))))",
        ],
        "(let ((calls nil)) (dotimes (i 600 calls) (push (list 'change-class (make-instance 's) 's2) calls)))",
        "(slot-value *answer* 'k)",
        "2",
    )
}

#[test]
fn make_load_form_recovers() {
    recovers(
        "(progn (defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y))))",
        "(length (multiple-value-list (make-load-form-saving-slots (make-instance 'point :y 2))))",
        "2",
    );
}

#[test]
fn make_load_form_selected_recovers() {
    recovers(
        "(progn (defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y))))",
        "(length (multiple-value-list (make-load-form-saving-slots (make-instance 'point :y 2) :slot-names '(x))))",
        "2",
    );
}

#[test]
fn slot_access_recovers() {
    recovers(
        "(progn (defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y))))",
        "(let ((p (make-instance 'point))) (setf (slot-value p 'y) 2) (slot-makunbound p 'x) (list (slot-boundp p 'x) (slot-exists-p p 'y) (slot-value p 'y)))",
        "(NIL T 2)",
    );
}

#[test]
fn add_and_remove_method_recovers() {
    recovers(
        "(progn (defgeneric g (x)) (defmethod g (x) 1))",
        "(let ((m (find-method #'g nil (list (find-class t))))) (remove-method #'g m) (add-method #'g m) (g 0))",
        "1",
    );
}

#[test]
fn compute_applicable_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(progn (defgeneric g (x)) (defmethod g ((x integer)) 1) (defmethod g (x) 2))"],
        "(list (list 'compute-applicable-methods #'g (list 5)))",
        "(length *answer*)",
        "2",
    )
}

#[test]
fn method_qualifiers_recovers() {
    recovers(
        "(progn (defgeneric g (x)) (defmethod g :before ((x integer)) 1))",
        "(method-qualifiers (find-method #'g '(:before) (list (find-class 'integer))))",
        "(:BEFORE)",
    );
}

#[test]
fn ensure_generic_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'ensure-generic-function 'fresh :lambda-list '(a b)))",
        "(if (fboundp 'fresh) t nil)",
        "T",
    )
}

#[test]
fn make_instances_obsolete_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'make-instances-obsolete 'point))",
        "(eq *answer* (find-class 'point))",
        "T",
    )
}

#[test]
fn class_name_recovers() {
    recovers(
        "(progn (defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y))))",
        "(class-name (class-of (make-instance 'point)))",
        "POINT",
    );
}

#[test]
fn set_class_name_recovers() {
    recovers(
        "(progn (defclass named () ()))",
        "(let ((c (find-class 'named))) (setf (class-name c) 'renamed) (class-name c))",
        "RENAMED",
    );
}

#[test]
fn keyword_call_recovers() {
    recovers(
        "(progn (defgeneric k (x &key)) (defmethod k (x &key a) a) (defmethod k ((x integer) &key b) (list b (call-next-method))))",
        "(k 1 :a 2 :b 3)",
        "(3 2)",
    );
}

#[test]
fn next_method_recovers() {
    recovers(
        "(progn (defgeneric n (x)) (defmethod n (x) (list x (next-method-p))) (defmethod n ((x integer)) (if (next-method-p) (call-next-method (+ x 1)) 0)))",
        "(n 1)",
        "(2 NIL)",
    );
}

#[test]
fn expand_defmethod_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defgeneric e (x))"],
        "(list (list 'defmethod '(defmethod e :around ((x integer) &optional y &rest r &key z) (declare (ignorable r)) (list (call-next-method) (next-method-p) #'call-next-method (lambda (v) (call-next-method v)) y z))))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_setf_defmethod_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'defmethod '(defmethod (setf place) (v (o integer)) v)))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_defgeneric_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'defgeneric '(defgeneric h (a b) (:documentation \"d\") (:argument-precedence-order b a) (:method-combination progn) (:method progn ((a integer) b) a))))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_defclass_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'defclass '(defclass w (standard-object) ((a :initarg :a :initform 1 :accessor wa :reader wr :writer ww :type integer :documentation \"d\") (s :allocation :class) b) (:default-initargs :a 2) (:documentation \"c\"))))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn define_class_recovers() {
    recovers(
        "(progn)",
        "(progn (defclass q () ((a :initform 1 :accessor qa))) (qa (make-instance 'q)))",
        "1",
    );
}

#[test]
fn define_method_recovers() {
    recovers(
        "(progn)",
        "(progn (defgeneric r (x)) (defmethod r ((x (eql 3))) x) (r 3))",
        "3",
    );
}
