//! Evaluation tests for the long form of DEFSETF.

use ncl_runtime::Runtime;

fn assert_sequence(forms: &[(&str, &str)], gc_stress: bool) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(gc_stress);
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn the_body_is_enclosed_in_a_block_named_by_the_access_function() {
    assert_sequence(
        &[
            (
                "(progn (defsetf v3-block (y) (val) \
                   (return-from v3-block `(setf (car ,y) ,val)) \
                   (error \"not reached\")) t)",
                "T",
            ),
            (
                "(let ((x (cons 1 2))) (list (setf (v3-block x) 3) x))",
                "(3 (3 . 2))",
            ),
        ],
        false,
    );
}

#[test]
fn the_body_sees_the_lexical_environment_of_the_definition() {
    assert_sequence(
        &[
            (
                "(let ((z 'car)) \
                   (defsetf v3-closure (y) (val) `(setf (,z ,y) ,val)) t)",
                "T",
            ),
            (
                "(let ((x (cons 1 2)) (z 9)) (list (setf (v3-closure x) 3) x z))",
                "(3 (3 . 2) 9)",
            ),
        ],
        false,
    );
}

#[test]
fn the_body_may_use_any_operator() {
    assert_sequence(
        &[
            ("(progn (defun v3-setter (v c) (setf (car c) v)) t)", "T"),
            (
                "(progn (defsetf v3-any (c) (v) \
                   (let ((call (list v c))) \
                     (loop while (null (cddr call)) do (push 'v3-setter call)) call)) t)",
                "T",
            ),
            (
                "(let ((x (list 1))) (list (setf (v3-any x) 2) x))",
                "(2 (2))",
            ),
        ],
        false,
    );
}

#[test]
fn setf_returns_every_value_of_the_storing_form() {
    assert_sequence(
        &[
            (
                "(progn (defsetf v3-values (c) (v) \
                   `(progn (rplaca ,c ,v) (values ,v 22))) t)",
                "T",
            ),
            (
                "(multiple-value-list (setf (v3-values (list 1)) 9))",
                "(9 22)",
            ),
        ],
        false,
    );
}

#[test]
fn subforms_are_evaluated_once_from_left_to_right() {
    assert_sequence(
        &[
            (
                "(progn (defsetf v3-order (a b) (v) `(list ,v ,b ,a ,b ,a)) t)",
                "T",
            ),
            (
                "(let ((log nil)) \
                   (flet ((note (x) (push x log) x)) \
                     (list (setf (v3-order (note 1) (note 2)) (note 3)) (reverse log))))",
                "((3 2 1 2 1) (1 2 3))",
            ),
        ],
        false,
    );
}

#[test]
fn optional_and_rest_parameters_receive_the_place_arguments() {
    assert_sequence(
        &[
            (
                "(progn (defsetf v3-optional (c &optional (n 0)) (v) \
                   `(setf (nth ,n ,c) ,v)) t)",
                "T",
            ),
            (
                "(let ((x (list 1 2))) \
                   (setf (v3-optional x) 3) (setf (v3-optional x 1) 4) x)",
                "(3 4)",
            ),
            (
                "(progn (defsetf v3-rest (&rest all) (v) `(list ,v ,@all)) t)",
                "T",
            ),
            ("(setf (v3-rest 1 2 3 4 5 6) 0)", "(0 1 2 3 4 5 6)"),
        ],
        false,
    );
}

#[test]
fn modify_macros_and_documentation_use_the_long_form() {
    assert_sequence(
        &[
            ("(progn (defun v3-modify (c) (car c)) t)", "T"),
            (
                "(progn (defsetf v3-modify (c) (v) (declare (ignorable c)) \"long\" \
                   `(setf (car ,c) ,v)) t)",
                "T",
            ),
            ("(documentation 'v3-modify 'setf)", "\"long\""),
            (
                "(let ((x (list 1))) (list (incf (v3-modify x)) x))",
                "(2 (2))",
            ),
        ],
        false,
    );
}

#[test]
fn two_store_variables_reach_the_body_in_order() {
    assert_sequence(
        &[
            ("(progn (defsetf v3-two (x) (a b) `(list ,x ,a ,b)) t)", "T"),
            (
                "(let ((definition (get 'v3-two 'ncl::definition))) \
                   (list (equal (funcall (first definition) '(1 2 3)) '(list 3 1 2)) \
                         (third definition)))",
                "(T 2)",
            ),
        ],
        false,
    );
}

#[test]
fn a_place_with_the_wrong_number_of_arguments_is_an_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defsetf v3-arity (c n) (v) `(setf (nth ,n ,c) ,v))")
        .unwrap_or_else(|error| panic!("define: {error}"));
    for place in ["(v3-arity (list 1))", "(v3-arity (list 1) 0 2)"] {
        let source = format!("(setf {place} 3)");
        assert!(runtime.eval(&source).is_err(), "{source}");
    }
}

#[test]
fn the_long_form_survives_gc_stress() {
    assert_sequence(
        &[
            (
                "(let ((z 'car)) \
                   (defsetf v3-stress (a b c d e) (v) \
                     (return-from v3-stress `(progn (setf (,z ,a) (list ,b ,c ,d ,e)) ,v))) t)",
                "T",
            ),
            (
                "(let ((x (list 0))) (list (setf (v3-stress x 1 2 3 4) 5) x))",
                "(5 ((1 2 3 4)))",
            ),
        ],
        true,
    );
}
