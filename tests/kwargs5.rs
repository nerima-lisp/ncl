//! End-to-end tests for compiled functions with larger argument lists.

mod common;

use common::{assert_eval_with_stress, run_ncl};

#[test]
fn compiled_defuns_preserve_incoming_argument_counts() {
    for (source, expected) in [
        ("(progn (defun zero () 42) (zero))", "42"),
        ("(progn (defun one (a) a) (one 1))", "1"),
        (
            "(progn (defun five (a b c d e) (list a b c d e)) (five 1 2 3 4 5))",
            "(1 2 3 4 5)",
        ),
        (
            "(progn (defun six (a b c d e f) (list a b c d e f)) (six 1 2 3 4 5 6))",
            "(1 2 3 4 5 6)",
        ),
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

#[test]
fn optional_arguments_distinguish_supplied_and_omitted_values() {
    for (source, expected) in [
        (
            "(progn (defun optional (&optional value) value) (optional 7))",
            "7",
        ),
        (
            "(progn (defun optional (&optional value) value) (optional))",
            "NIL",
        ),
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

#[test]
fn omitted_optional_arguments_leave_rest_and_keys_empty() {
    for (source, expected) in [
        (
            "(multiple-value-bind (a b) (values 1) (list a b))",
            "(1 NIL)",
        ),
        (
            "(multiple-value-bind (a b c) (values) (list a b c))",
            "(NIL NIL NIL)",
        ),
        ("(multiple-value-bind (a) (values 1 2) a)", "1"),
        ("(multiple-value-bind () (values 1) 2)", "2"),
        (
            "(block nil (multiple-value-bind (a b) (values 1) (return (list a b))))",
            "(1 NIL)",
        ),
        (
            "(funcall (lambda (&optional a &key b) (list a b)))",
            "(NIL NIL)",
        ),
        (
            "(funcall (lambda (&optional a &rest r) (list a r)))",
            "(NIL NIL)",
        ),
        (
            "(funcall (lambda (x &optional (a 2 ap) b &rest r) (list x a ap b r)) 1)",
            "(1 2 NIL NIL NIL)",
        ),
        (
            "(funcall (lambda (&optional a b &key (c 3 cp)) (list a b c cp)) 1)",
            "(1 NIL 3 NIL)",
        ),
        (
            "(funcall (lambda (&optional a b &rest r &key c) (list a b r c)))",
            "(NIL NIL NIL NIL)",
        ),
        (
            "(funcall (lambda (&optional a &rest r) (list a r)) 1)",
            "(1 NIL)",
        ),
        (
            "(funcall (lambda (&optional a &rest r) (list a r)) 1 2 3)",
            "(1 (2 3))",
        ),
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

#[test]
fn omitted_parameters_beyond_the_argument_registers_are_nil() {
    for (source, expected) in [
        (
            "(multiple-value-bind (a b c d e) (values) (list a b c d e))",
            "(NIL NIL NIL NIL NIL)",
        ),
        (
            "(multiple-value-bind (a b c d e) (values 1 2 3 4) (list a b c d e))",
            "(1 2 3 4 NIL)",
        ),
        (
            "(multiple-value-bind (a b c d e f g) (values 1 2 3 4 5) (list a b c d e f g))",
            "(1 2 3 4 5 NIL NIL)",
        ),
        (
            "(funcall (lambda (&optional a b c d e &rest r) (list a b c d e r)))",
            "(NIL NIL NIL NIL NIL NIL)",
        ),
        (
            "(progn (defun f (&optional a b c d (e 5 ep) f) (list a b c d e ep f)) (f 1))",
            "(1 NIL NIL NIL 5 NIL NIL)",
        ),
        (
            "(let ((x 9)) (funcall (lambda (&optional a b c d e) (list x a b c d e)) 1))",
            "(9 1 NIL NIL NIL NIL)",
        ),
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

#[test]
fn closures_assign_the_variables_their_parameters_bind() {
    for source in [
        "(multiple-value-bind (a) (values 1) (funcall (lambda () (setq a 2))) a)",
        "(funcall (lambda (a) (funcall (lambda () (setq a 2))) a) 1)",
        "(funcall (lambda (&optional a) (funcall (lambda () (setq a 2))) a))",
        "(funcall (lambda (&rest a) (funcall (lambda () (setq a 2))) a) 1)",
        "(funcall (lambda (&key a) (funcall (lambda () (setq a 2))) a) :a 1)",
        "(funcall (lambda (&aux a) (funcall (lambda () (setq a 2))) a))",
        "(flet ((g (a) (funcall (lambda () (setq a 2))) a)) (g 1))",
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "2",
            "{source}"
        );
    }
}

#[test]
fn boxed_and_omitted_parameters_survive_gc_stress() {
    assert_eval_with_stress(
        "(funcall (lambda (a b c &optional d e f) (funcall (lambda () (setq a b b c c d d e))) (list a b c d e f)) (list 1) (list 2) (list 3) (list 4))",
        "((2) (3) (4) NIL NIL NIL)",
    );
}

#[test]
fn multiple_value_bind_binds_special_variables_dynamically() {
    for (source, expected) in [
        (
            "(progn (defvar *x* 0) (defun rx () *x*) (list (multiple-value-bind (*x*) (values 1) (rx)) *x*))",
            "(1 0)",
        ),
        (
            "(progn (defun ry () (declare (special y)) y) (multiple-value-bind (y) (values 1) (declare (special y)) (ry)))",
            "1",
        ),
    ] {
        let output = run_ncl(source);
        assert!(output.status.success(), "{source}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

#[test]
fn rest_arguments_preserve_six_values() {
    let source = "(progn (defun rest (&rest values) values) (rest 1 2 3 4 5 6))";
    let output = run_ncl(source);
    assert!(output.status.success(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(1 2 3 4 5 6)"
    );
}

#[test]
fn keyword_arguments_preserve_five_pairs() {
    let source = "(progn (defun keywords (&key a b c d e) (list a b c d e)) (keywords :a 1 :b 2 :c 3 :d 4 :e 5))";
    let output = run_ncl(source);
    assert!(output.status.success(), "{source}: {output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "(1 2 3 4 5)"
    );
}

#[test]
fn return_from_crosses_a_closure() {
    let source = "(block done (funcall (lambda () (return-from done 42))))";
    let output = run_ncl(source);
    assert!(output.status.success(), "{source}: {output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}
