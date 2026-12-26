//! Special parameters are dynamically bound (CLHS 3.1.2.1.1 and 3.3.4).

use ncl_runtime::Runtime;

fn check(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn a_parameter_named_by_a_global_special_is_visible_to_callees() {
    check(&[
        (
            "(progn (defvar *q* 1) (defun read-q () *q*) (defun bind-q (*q*) (read-q)) (list (bind-q 3) *q*))",
            "(3 1)",
        ),
        ("(funcall (lambda (*q*) (read-q)) 4)", "4"),
        (
            "(labels ((f (*q*) (if (> *q* 0) (+ (read-q) (f (- *q* 1))) 0))) (list (f 5) *q*))",
            "(15 1)",
        ),
    ]);
}

#[test]
fn nested_special_bindings_restore_values_and_initialization_order() {
    check(&[
        ("(defvar *binding-test* 10)", "*BINDING-TEST*"),
        (
            "(list (let ((*binding-test* 20)) (let ((*binding-test* 30)) *binding-test*)) *binding-test*)",
            "(30 10)",
        ),
        (
            "(let ((*binding-test* 20)) (let ((x *binding-test*) (*binding-test* 30)) (list x *binding-test*)))",
            "(20 30)",
        ),
        (
            "(list (catch 'done (let ((*binding-test* 20)) (throw 'done *binding-test*))) *binding-test*)",
            "(20 10)",
        ),
        (
            "(list (catch 'done (let ((*binding-test* 20)) (let ((*binding-test* (throw 'done 7))) *binding-test*))) *binding-test*)",
            "(7 10)",
        ),
    ]);
}

#[test]
fn compiled_special_binding_survives_gc_stress_and_strict_forwarding() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let source = "(progn (defvar *gc-binding* (list 1 2)) (list (let ((*gc-binding* (list 3 4))) (list *gc-binding* (list 5 6))) *gc-binding*))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(value), "(((3 4) (5 6)) (1 2))");
}

#[test]
fn every_parameter_kind_binds_dynamically_and_later_init_forms_see_it() {
    check(&[
        (
            "(symbol-name
               (progn (defvar *a* 0) (defun peek () *a*)
                      (defun opt (&optional (*a* 7) (seen (peek))) (list *a* seen (peek)))))",
            "\"OPT\"",
        ),
        ("(list (opt) (opt 2) *a*)", "((7 7 7) (2 2 2) 0)"),
        (
            "(progn (defun keyed (&key ((:w *a*) 5)) (symbol-value '*a*))
                    (list (keyed) (keyed :w 7) *a*))",
            "(5 7 0)",
        ),
        (
            "(progn (defun rested (&rest *a*) (peek)) (list (rested 1 2) *a*))",
            "((1 2) 0)",
        ),
        (
            "(progn (defun auxed (x &aux (*a* (+ x 1))) (peek)) (list (auxed 8) *a*))",
            "(9 0)",
        ),
        (
            "(progn (defun plain (x *a*) (list x (peek))) (list (plain 1 2) *a*))",
            "((1 2) 0)",
        ),
    ]);
}

#[test]
fn a_special_declaration_applies_to_the_parameters_of_local_functions() {
    check(&[
        (
            "(progn (defun read-v () (declare (special v)) v)
                    (flet ((f (v) (declare (special v)) (+ v (read-v)))) (f 6)))",
            "12",
        ),
        (
            "((lambda (v) (declare (special v)) (+ (read-v) 1)) 14)",
            "15",
        ),
    ]);
}

#[test]
fn a_declared_special_body_reads_the_dynamic_binding_not_the_outer_lexical() {
    check(&[
        (
            "(progn (defvar *seed* nil) (let ((x 1)) (declare (special x)) (let ((x 2)) (locally (declare (special x)) x))))",
            "1",
        ),
        (
            "(let ((y 1)) (declare (special y)) (let ((y 2)) (flet ((f () y)) (declare (special y)) (list y (f)))))",
            "(1 2)",
        ),
        (
            "(let ((z 1)) (declare (special z)) (let ((z 2)) (labels ((f () z)) (declare (special z)) (list z (f)))))",
            "(1 2)",
        ),
    ]);
}

#[test]
fn the_binding_is_restored_after_a_non_local_exit_and_keeps_multiple_values() {
    check(&[
        (
            "(progn (defvar *d* 0)
                    (defun leave (*d*) (throw 'out *d*))
                    (list (catch 'out (leave 3)) *d*))",
            "(3 0)",
        ),
        (
            "(progn (defun two (*d*) (values *d* 2)) (list (multiple-value-list (two 9)) *d*))",
            "((9 2) 0)",
        ),
        (
            "(progn (defun closing (*d*) (lambda () *d*)) (funcall (closing 5)))",
            "0",
        ),
    ]);
}
