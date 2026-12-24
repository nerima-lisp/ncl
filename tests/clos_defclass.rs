//! End-to-end tests for DEFCLASS slot options and unbound slots.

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
fn reading_an_unbound_slot_signals_unbound_slot() {
    // CLHS 7.5.3: SLOT-VALUE on an unbound slot calls SLOT-UNBOUND.
    assert_eval(
        "(progn (defclass c () ((a :reader read-a)))
           (let ((i (make-instance 'c)))
             (list (handler-case (slot-value i 'a) (unbound-slot () :signaled))
                   (handler-case (read-a i) (unbound-slot () :signaled))
                   (slot-boundp i 'a))))",
        "(:SIGNALED :SIGNALED NIL)",
    );
}

#[test]
fn a_slot_unbound_method_supplies_the_value() {
    assert_eval(
        "(progn (defclass c () ((a)))
           (defmethod slot-unbound ((class t) (object c) (name t)) (list :missing name))
           (slot-value (make-instance 'c) 'a))",
        "(:MISSING A)",
    );
}

#[test]
fn initforms_are_evaluated_for_each_instance_in_their_environment() {
    assert_eval(
        "(let ((count 0))
           (defclass c () ((a :initform (setq count (+ count 1)) :initarg :a)
                           (b :initform 'quoted)))
           (defclass d (c) ())
           (let ((first (make-instance 'c))
                 (given (make-instance 'c :a 10))
                 (second (make-instance 'd)))
             (list (slot-value first 'a) (slot-value given 'a) (slot-value second 'a)
                   (slot-value second 'b) count)))",
        "(1 10 2 QUOTED 2)",
    );
}

#[test]
fn accessors_and_writers_are_methods_that_store_the_slot() {
    assert_eval(
        "(progn (defclass c () ((a :accessor slot-a :writer write-a)))
           (defclass d () ((a :accessor slot-a)))
           (let ((i (make-instance 'c))
                 (j (make-instance 'd)))
             (setf (slot-a i) 1)
             (setf (slot-a j) 2)
             (let ((before (slot-a i)))
               (write-a 3 i)
               (list before (slot-a i) (slot-a j)))))",
        "(1 3 2)",
    );
}

#[test]
fn defclass_returns_the_class_and_rejects_invalid_definitions() {
    assert_eval(
        "(list (eq (defclass c () ()) (find-class 'c))
           (handler-case (eval '(defclass e1 () (a a))) (program-error () :rejected))
           (handler-case (eval '(defclass e2 () ((a :initform 1 :initform 2))))
             (program-error () :rejected))
           (handler-case (eval '(defclass e3 () ((a :unknown 1))))
             (program-error () :rejected))
           (handler-case (eval '(defclass e4 () () (:default-initargs :x 1 :x 2)))
             (program-error () :rejected))
           (handler-case (eval '(defclass e5 () () (:unknown)))
             (program-error () :rejected)))",
        "(T :REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}

#[test]
fn class_names_can_be_reassigned() {
    assert_eval(
        "(let* ((c (defclass k () ()))
                (i (make-instance c))
                (named (type-of i)))
           (setf (class-name c) nil)
           (list named (class-name c) (eq (type-of i) c) (typep i c)))",
        "(K NIL T T)",
    );
    assert_eval(
        "(let ((c (defclass k () ())))
           (setf (find-class 'k) nil)
           (list (find-class 'k nil) (eq (type-of (make-instance c)) c)))",
        "(NIL T)",
    );
}

#[test]
fn a_fill_pointer_vector_keeps_its_vector_class() {
    assert_eval(
        "(list (class-name (class-of (make-array '(3) :element-type 'character :fill-pointer t)))
           (class-name (class-of (make-array '(10) :fill-pointer t :adjustable t))))",
        "(\"STRING\" \"VECTOR\")",
    );
}

#[test]
fn type_of_and_find_class_accept_objects_without_a_named_class() {
    assert_eval(
        "(list (eq (type-of #\\a) 'standard-char)
           (eq (type-of (list 1)) 'cons)
           (find-class (make-symbol \"NOPE\") nil))",
        "(T T NIL)",
    );
}

#[test]
fn a_renamed_structure_class_still_prints_its_instances() {
    assert_eval(
        "(progn (defstruct s)
           (setf (class-name (find-class 's)) 'x)
           (list (class-name (find-class 's))
                 (with-output-to-string (out) (prin1 (make-s) out))))",
        "(X \"#S(S)\")",
    );
}

#[test]
fn setf_find_class_replaces_and_removes_a_structure_class() {
    // CLHS FIND-CLASS: NIL removes the association.
    assert_eval(
        "(progn (defstruct s)
           (setf (find-class 's) nil)
           (find-class 's nil))",
        "NIL",
    );
    assert_eval(
        "(progn (defstruct s)
           (defclass other () ())
           (setf (find-class 's) (find-class 'other))
           (eq (find-class 's) (find-class 'other)))",
        "T",
    );
}

#[test]
fn a_structure_instance_keeps_its_class_when_the_name_is_rebound() {
    assert_eval(
        "(progn (defstruct s)
           (let ((i (make-s)))
             (setf (find-class 's) nil)
             (list (class-name (class-of i))
                   (with-output-to-string (out) (prin1 i out)))))",
        "(S \"#S(S)\")",
    );
    assert_eval(
        "(progn (defstruct s)
           (defclass other () ())
           (let ((i (make-s)))
             (setf (find-class 's) (find-class 'other))
             (class-name (class-of i))))",
        "S",
    );
}

#[test]
fn defclass_redefines_a_removed_structure_name() {
    assert_eval(
        "(progn (defstruct s)
           (setf (find-class 's) nil)
           (defclass s () ())
           (eq (class-of (make-instance 's)) (find-class 's)))",
        "T",
    );
}

#[test]
fn a_class_object_outlives_its_name() {
    // CLHS FIND-CLASS: removing the association leaves the class object usable.
    assert_eval(
        "(progn (defclass k () ())
           (let* ((c (find-class 'k))
                  (i (make-instance c)))
             (setf (find-class 'k) nil)
             (let ((typed (typep i c)))
               (setf (find-class 'k2) c)
               (setf (class-name c) 'z)
               (list typed (eq (find-class 'k2) c) (class-name c)))))",
        "(T T Z)",
    );
}

#[test]
fn subtypep_follows_renamed_and_aliased_classes() {
    assert_eval(
        "(progn (defclass k () ())
           (setf (class-name (find-class 'k)) 'z)
           (multiple-value-list (subtypep 'k 'standard-object)))",
        "(T T)",
    );
    assert_eval(
        "(progn (defclass k () ())
           (setf (find-class 'k2) (find-class 'k))
           (multiple-value-list (subtypep 'k2 'k)))",
        "(T T)",
    );
}

#[test]
fn a_structure_includes_a_structure_whose_name_was_rebound() {
    // CLHS DEFSTRUCT :INCLUDE names a structure, whatever FIND-CLASS now says.
    assert_eval(
        "(progn (defstruct s a)
           (setf (find-class 's) nil)
           (defstruct (c (:include s)))
           (s-a (make-c :a 1)))",
        "1",
    );
    assert_eval(
        "(handler-case (macroexpand-1 '(defstruct (c (:include missing))))
           (type-error () :rejected))",
        ":REJECTED",
    );
    assert_eval(
        "(progn (defstruct s a)
           (defclass other () ())
           (setf (find-class 's) (find-class 'other))
           (defstruct (c (:include s)))
           (s-a (make-c :a 1)))",
        "1",
    );
}

#[test]
fn redefining_a_class_keeps_the_class_object_and_its_subclasses() {
    // CLHS 4.3.6 and DEFCLASS: the class of that proper name is redefined, and
    // the changes reach its subclasses.
    assert_eval(
        "(let ((parent (eval '(defclass p () ((a :initform 1)))))
               (child (eval '(defclass k (p) ((b :initform 2)))))
               (old (eval '(make-instance 'k))))
           (list (eq parent (eval '(defclass p () ((a :initform 3 :initarg :a)))))
                 (eq child (find-class 'k))
                 (typep old 'p)
                 (slot-value old 'a)
                 (slot-value (make-instance 'k) 'a)
                 (slot-value (make-instance 'k :a 4) 'a)
                 (eq child (eval '(defclass k (p) ((b :initform 5)))))
                 (slot-value (make-instance 'k) 'b)
                 (class-name parent)))",
        "(T T T 1 3 4 T 5 P)",
    );
}

#[test]
fn redefining_a_class_keeps_the_values_of_its_shared_slots() {
    // CLHS 4.3.6: a slot shared in the old and the new class keeps its value.
    assert_eval(
        "(progn (defclass s () ((a :allocation :class :initform 1)))
           (let ((old (make-instance 's)))
             (setf (slot-value old 'a) 2)
             (eval '(defclass s () ((a :allocation :class :initform 3))))
             (list (slot-value old 'a) (slot-value (make-instance 's) 'a))))",
        "(2 2)",
    );
}

#[test]
fn a_shared_slot_keeps_its_value_when_the_class_stops_inheriting_it() {
    // CLHS 4.3.6: the slot is shared in the old and the new class. The new slot
    // is no longer the one of the superclass.
    assert_eval(
        "(progn (defclass p () ((x :allocation :class :initform 1)))
           (defclass k (p) ())
           (let ((parent (make-instance 'p))
                 (child (make-instance 'k)))
             (setf (slot-value child 'x) 2)
             (eval '(defclass k (p) ((x :allocation :class :initform 3))))
             (let ((kept (slot-value child 'x)))
               (setf (slot-value child 'x) 4)
               (list kept (slot-value parent 'x) (slot-value (make-instance 'k) 'x)))))",
        "(2 2 4)",
    );
}

/// Check `expected` after `setup` and each way to expand `redefinition` without
/// evaluating it.
fn assert_unevaluated(setup: &str, redefinition: &str, check: &str, expected: &str) {
    let unevaluated = [
        format!("(when nil {redefinition})"),
        format!("(macroexpand-1 '{redefinition})"),
    ];
    for form in unevaluated {
        let source = format!("(progn (eval '(progn {setup})) (eval '{form}) (eval '{check}))");
        assert_eval(&source, expected);
    }
}

#[test]
fn an_unevaluated_redefinition_keeps_the_initforms_of_the_class() {
    // CLHS 3.1.2.1.2.2: expanding a macro form does not evaluate it.
    let setup = "(defclass p () ((a :initform 1))) (defclass k (p) ())";
    let check = "(list (slot-value (make-instance 'p) 'a) (slot-value (make-instance 'k) 'a))";
    for redefinition in ["(defclass p () (a))", "(defclass p () ((a :initform 3)))"] {
        assert_unevaluated(setup, redefinition, check, "(1 1)");
    }
}

#[test]
fn an_unevaluated_redefinition_keeps_the_initargs_of_the_class() {
    assert_unevaluated(
        "(defclass p () ((a :initarg :old))) (defclass k (p) ())",
        "(defclass p () ((a :initarg :new)))",
        "(list (slot-value (make-instance 'k :old 1) 'a)
               (handler-case (make-instance 'k :new 1) (error () :rejected)))",
        "(1 :REJECTED)",
    );
}

#[test]
fn an_unevaluated_redefinition_keeps_the_superclasses_of_the_class() {
    assert_unevaluated(
        "(defclass m () ()) (defclass p () (a)) (defclass k (p) ())
         (defvar *old* (make-instance 'k))",
        "(defclass p (m) (a))",
        "(list (typep *old* 'm) (typep (make-instance 'k) 'm) (typep *old* 'p))",
        "(NIL NIL T)",
    );
}

#[test]
fn an_unevaluated_redefinition_that_moves_slots_keeps_the_class_object() {
    assert_unevaluated(
        "(defclass p () (a)) (defvar *class* (find-class 'p))",
        "(defclass p () (b a))",
        "(eq *class* (find-class 'p))",
        "T",
    );
}

#[test]
fn a_defclass_form_redefines_the_class_each_time_it_is_evaluated() {
    // CLHS DEFCLASS: evaluating the form defines the class.
    assert_eval(
        "(progn (defun original () (defclass p () ((a :initform 1 :initarg :a))))
           (defun changed () (defclass p () ((a :initform 2))))
           (let ((class (original)) (values nil))
             (dolist (define '(changed original))
               (push (eq class (funcall define)) values)
               (push (slot-value (make-instance 'p) 'a) values))
             (push (slot-value (make-instance 'p :a 3) 'a) values)
             (reverse values)))",
        "(T 2 T 1 3)",
    );
}

#[test]
fn a_redefinition_without_a_class_precedence_list_changes_nothing() {
    // CLHS 4.3.5: an error is signaled when there is no consistent order. K has
    // M before P, and the redefinition would put P before M.
    assert_eval(
        "(progn (eval '(progn (defclass m () ()) (defclass p () ((a :initform 1)))
                         (defclass k (m p) ())))
           (list (handler-case (eval '(defclass p (m) ((a :initform 2)))) (error () :rejected))
                 (typep (make-instance 'p) 'm)
                 (slot-value (make-instance 'p) 'a)
                 (slot-value (make-instance 'k) 'a)))",
        "(:REJECTED NIL 1 1)",
    );
}

#[test]
fn a_redefinition_that_moves_slots_needs_a_class_precedence_list_too() {
    // CLHS 4.3.5: B is a subclass of A, so A cannot precede it.
    assert_eval(
        "(let ((x (eval '(progn (defclass a () ()) (defclass b (a) ()) (defclass x () ())))))
           (list (handler-case (eval '(defclass x (a b) (y))) (error () :rejected))
                 (eq x (find-class 'x))
                 (typep (make-instance 'x) 'a)))",
        "(:REJECTED T NIL)",
    );
}

#[test]
fn a_replaced_class_does_not_block_its_former_superclasses() {
    assert_eval(
        "(progn (eval '(progn (defclass m () ()) (defclass p () ()) (defclass k (m p) ())))
           (eval '(defclass k () (q)))
           (eval '(defclass p (m) ()))
           (list (typep (make-instance 'p) 'm) (typep (make-instance 'k) 'p)))",
        "(T NIL)",
    );
}

#[test]
fn a_class_without_a_precedence_list_does_not_block_its_superclasses() {
    assert_eval(
        "(let ((a (eval '(defclass a () ()))))
           (eval '(progn (defclass b (a) ()) (defclass x (a b) ())))
           (eq a (eval '(defclass a () ()))))",
        "T",
    );
}

#[test]
fn a_redefinition_reaches_every_level_of_a_class_with_several_superclasses() {
    // CLHS 4.3.6: the changes to a class are propagated to all its subclasses.
    assert_eval(
        "(progn (eval '(defclass top () ((a :initform 1))))
           (eval '(defclass left (top) ()))
           (eval '(defclass right (top) ((b :initform 2))))
           (eval '(defclass bottom (left right) ((c :initform 3))))
           (let ((old (make-instance 'bottom)))
             (eval '(defclass top () ((a :initform 4 :initarg :a))))
             (eval '(defclass right (top) ((b :initform 5))))
             (let ((new (make-instance 'bottom))
                   (given (make-instance 'bottom :a 6)))
               (list (slot-value old 'a) (slot-value old 'b) (slot-value old 'c)
                     (slot-value new 'a) (slot-value new 'b) (slot-value new 'c)
                     (slot-value given 'a)))))",
        "(1 2 3 4 5 3 6)",
    );
}

#[test]
fn a_redefined_class_passes_its_new_superclass_on_to_its_subclasses() {
    // CLHS 4.3.6 and 7.5.3: the subclass inherits the shared slot of the
    // superclass that the redefinition adds.
    assert_eval(
        "(let ((a (eval '(defclass a () ((x :allocation :class :initform 1))))))
           (eval '(defclass c (a) ()))
           (eval '(defclass m () ((x :allocation :class :initform 2))))
           (list (eq a (eval '(defclass a (m) ())))
                 (progn (setf (slot-value (make-instance 'c) 'x) 9)
                        (slot-value (make-instance 'm) 'x))
                 (typep (make-instance 'c) 'm)))",
        "(T 9 T)",
    );
}

#[test]
fn an_instance_keeps_its_slot_values_when_the_slots_of_its_class_move() {
    // CLHS 4.3.6.1: a local slot of both definitions keeps its value.
    assert_eval(
        "(let ((old (progn (eval '(defclass m () ((a :initform 1) (b :initform 2))))
                           (make-instance 'm))))
           (eval '(defclass m () ((b :initform 3))))
           (list (slot-value old 'b)
                 (slot-value (make-instance 'm) 'b)
                 (slot-exists-p (make-instance 'm) 'a)))",
        "(2 3 NIL)",
    );
}

#[test]
fn defclass_leaves_a_class_with_another_proper_name_alone() {
    // CLHS DEFCLASS redefines the class only when the name is its proper name.
    assert_eval(
        "(let ((c (eval '(defclass k () ()))))
           (setf (class-name c) 'other)
           (list (eq c (eval '(defclass k () ()))) (class-name c)))",
        "(NIL OTHER)",
    );
}

#[test]
fn a_circular_redefinition_leaves_the_subclass_usable() {
    assert_eval(
        "(progn (eval '(defclass a () ((x :initform 1))))
           (eval '(defclass b (a) ()))
           (handler-case (eval '(defclass a (b) ((x :initform 2)))) (error () nil))
           (slot-value (make-instance 'b) 'x))",
        "1",
    );
}

#[test]
fn an_initform_is_inherited_from_the_most_specific_class_that_has_one() {
    // CLHS 7.5.3, whatever :ALLOCATION the overriding slot has.
    assert_eval(
        "(progn (defclass a () ((s :allocation :class :initform 'x)))
           (defclass b (a) ((s :allocation :instance)))
           (defclass c () ((s :allocation :instance :initform 'y)))
           (defclass d (c) ((s :allocation :class)))
           (list (slot-value (make-instance 'b) 's) (slot-value (make-instance 'd) 's)))",
        "(X Y)",
    );
    assert_eval(
        "(progn (defclass top () ((s :initform :top)))
           (defclass left (top) ())
           (defclass right (top) ((s :initform :right)))
           (defclass bottom (left right) ())
           (slot-value (make-instance 'bottom) 's))",
        ":RIGHT",
    );
}

#[test]
fn a_defclass_form_that_is_not_a_proper_list_signals_an_error() {
    // CLHS DEFCLASS: superclasses, slots, slot specifiers and options are lists.
    assert_eval(
        "(mapcar (lambda (form)
                   (handler-case (progn (eval form) form) (error () :rejected)))
                 '((defclass) (defclass c 1) (defclass c () 1) (defclass c () (1))
                   (defclass c () () (:documentation . \"a\"))))",
        "(:REJECTED :REJECTED :REJECTED :REJECTED :REJECTED)",
    );
}

#[test]
fn a_compiled_file_defines_its_classes_in_a_process_that_did_not_compile_it() -> std::io::Result<()>
{
    // CLHS DEFCLASS and 3.2.3: loading the compiled form defines the class.
    let source = std::env::temp_dir().join(format!("ncl-defclass-{}.lisp", std::process::id()));
    let compiled = source.with_extension("fasl");
    std::fs::write(
        &source,
        "(defclass p () ((a :initarg :a) (s :allocation :class :initform 5)))
         (defclass k (p) ((b :initform 2)))",
    )?;
    assert_eval(
        &format!("(progn (compile-file \"{}\") 1)", source.display()),
        "1",
    );
    assert_eval(
        &format!(
            "(progn (load \"{}\")
               (let ((i (make-instance 'k :a 3)))
                 (list (slot-value i 'a) (slot-value i 'b) (slot-value i 's))))",
            compiled.display()
        ),
        "(3 2 5)",
    );
    std::fs::remove_file(source)?;
    std::fs::remove_file(compiled)
}
