//! CLOS operations either recover from exhaustion or succeed without allocating.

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
fn make_load_form_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'make-load-form-saving-slots (make-instance 'point :y 2)))",
        "*value-count*",
        "2",
    )
}

#[test]
fn make_load_form_selected_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'make-load-form-saving-slots (make-instance 'point :y 2) :slot-names '(x)))",
        "*value-count*",
        "2",
    )
}

#[test]
fn slot_access_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::succeeds_sequence_when_full(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(let ((p (make-instance 'point))) (list (list (list 'common-lisp::slot-value-set p 'y 2) 2) (list (list 'slot-makunbound p 'x) p) (list (list 'slot-boundp p 'x) nil) (list (list 'slot-exists-p p 'y) t) (list (list 'slot-value p 'y) 2)))",
    )
}

#[test]
fn add_and_remove_method_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::succeeds_when_full(
        &["(progn (defgeneric g (x)) (defmethod g (x) 1))"],
        "(list (list 'remove-method #'g (find-method #'g nil (list (find-class t)))))",
        "(null (find-method #'g nil (list (find-class t)) nil))",
        "T",
    )?;
    super::clos_direct_exhaustion_tests::recovers(
        &[
            "(progn (defgeneric g (x)) (defmethod g (x) 1) (defvar *m* (find-method #'g nil (list (find-class t)))) (remove-method #'g *m*))",
        ],
        "(list (list 'add-method #'g *m*))",
        "(g 0)",
        "1",
    )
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
fn method_qualifiers_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::succeeds_when_full(
        &["(progn (defgeneric g (x)) (defmethod g :before ((x integer)) 1))"],
        "(list (list 'method-qualifiers (find-method #'g '(:before) (list (find-class 'integer)))))",
        "*answer*",
        "(:BEFORE)",
    )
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
    super::clos_direct_exhaustion_tests::succeeds_when_full(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'make-instances-obsolete 'point))",
        "(eq *answer* (find-class 'point))",
        "T",
    )
}

#[test]
fn class_name_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defclass point () ((x :initarg :x :initform 1 :accessor point-x) (y :initarg :y)))"],
        "(list (list 'class-name (class-of (make-instance 'point))))",
        "*answer*",
        "POINT",
    )
}

#[test]
fn set_class_name_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &[],
        "(let ((calls nil)) (dotimes (i 600 calls) (let* ((name (gensym)) (class (progn (eval (list 'defclass name nil nil)) (find-class name)))) (push (list 'common-lisp::%class-name-set class 'renamed) calls))))",
        "(class-name (second *attempt*))",
        "RENAMED",
    )
}

#[test]
fn keyword_call_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_dispatch(
        &[
            "(progn (defvar *entered* nil) (defgeneric k (x &key)) (defmethod k (x &key a) (setq *entered* t) a) (defmethod k ((x integer) &key b) (setq *entered* t) (list b (call-next-method))))",
        ],
        "(list (list 'common-lisp::%clos-dispatch 'k (list 1 :a 2 :b 3)))",
        "*answer*",
        "(3 2)",
    )
}

#[test]
fn next_method_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_dispatch(
        &[
            "(progn (defvar *entered* nil) (defgeneric n (x)) (defmethod n (x) (setq *entered* t) (list x (next-method-p))) (defmethod n ((x integer)) (setq *entered* t) (if (next-method-p) (call-next-method (+ x 1)) 0)))",
        ],
        "(list (list 'common-lisp::%clos-dispatch 'n (list 1)))",
        "*answer*",
        "(2 NIL)",
    )
}

#[test]
fn expand_defmethod_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &["(defgeneric e (x))"],
        "(list (list 'defmethod '(defmethod e :around ((x integer) &optional y &rest r &key z) (declare (ignorable r)) (list (call-next-method) (next-method-p) #'call-next-method (lambda (v) (call-next-method v)) y z)) nil))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_setf_defmethod_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'defmethod '(defmethod (setf place) (v (o integer)) v) nil))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_defgeneric_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers(
        &[],
        "(list (list 'defgeneric '(defgeneric h (a b) (:documentation \"d\") (:argument-precedence-order b a) (:method-combination progn) (:method progn ((a integer) b) a)) nil))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn expand_defclass_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &[],
        "(let ((calls nil)) (dotimes (i 600 calls) (let ((form (copy-tree '(defclass w (standard-object) ((a :initarg :a :initform 1 :accessor wa :reader wr :writer ww :type integer :documentation \"d\") (s :allocation :class) b) (:default-initargs :a 2) (:documentation \"c\"))))) (setf (second form) (gensym)) (push (list 'defclass form nil) calls))))",
        "(consp *answer*)",
        "T",
    )
}

#[test]
fn define_class_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &[],
        "(let ((calls nil)) (dotimes (i 600 calls) (push (list 'common-lisp::%clos-define-class (gensym) nil '((a :initform 1 :accessor qa))) calls)))",
        "(let ((name (second *attempt*))) (unless (slot-exists-p (allocate-instance (find-class name)) 'a) (error \"missing slot\")) (eval (list 'defclass name nil '((a :initform 1 :accessor qa)))) (qa (make-instance name)))",
        "1",
    )
}

#[test]
fn define_method_recovers() -> Result<(), super::RuntimeError> {
    super::clos_direct_exhaustion_tests::recovers_fresh(
        &["(defun method-body (next arguments x) (declare (ignore next arguments)) x)"],
        "(let ((calls nil)) (dotimes (i 600 calls) (let ((name (gensym))) (eval (list 'defgeneric name '(x))) (push (list 'common-lisp::%clos-add-method name '((x (eql 3))) #'method-body) calls))))",
        "(funcall (symbol-function (second *attempt*)) 3)",
        "3",
    )
}
