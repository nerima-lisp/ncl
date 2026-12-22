//! Integration coverage for SETF function names.

use ncl_runtime::Runtime;

#[test]
fn global_macro_places_expand_before_setf_functions() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(progn (defmacro mp (x) `(car ,x)) t)", "T"),
        (
            "(progn (defun (setf mp) (v x) (declare (ignore v x)) :wrong) t)",
            "T",
        ),
        ("(let ((c (list 1))) (list (setf (mp c) 2) c))", "(2 (2))"),
        ("(progn (defmacro mp-no-setter (x) `(mp ,x)) t)", "T"),
        (
            "(let ((c (list 1))) (list (setf (mp-no-setter c) 3) c))",
            "(3 (3))",
        ),
        (
            "(multiple-value-bind (temps forms stores writer reader) (get-setf-expansion '(mp-no-setter c)) (declare (ignore temps stores)) (list forms (car (second writer)) (car reader)))",
            "((COMMON-LISP-USER:C) RPLACA CAR)",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    runtime
        .eval("(defmacro mp-loop (x) `(mp-loop ,x))")
        .unwrap_or_else(|error| panic!("macro definition: {error}"));
    assert!(runtime.eval("(get-setf-expansion '(mp-loop c))").is_err());
}

#[test]
fn setf_place_can_be_compiled_before_its_setter_is_defined() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn (defun update-later (cell) (setf (later-accessor cell) 42)) t)",
            "T",
        ),
        (
            "(progn (defun (setf later-accessor) (value cell) (rplaca cell value) value) t)",
            "T",
        ),
        (
            "(let ((cell (list 1))) (list (update-later cell) cell))",
            "(42 (42))",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn setf_function_names_share_a_binding_separate_from_the_symbol_function() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(progn (defun cmp2-f (x) (+ x 1)) t)", "T"),
        (
            "(progn (defun (setf cmp2-f) (value object) (list value object)) t)",
            "T",
        ),
        ("(fboundp '(setf cmp2-f))", "T"),
        ("(funcall #'(setf cmp2-f) 2 3)", "(2 3)"),
        (
            "(flet ((fdefinition (x) (declare (ignore x)) (lambda (&rest args) :wrong))) (funcall #'(setf cmp2-f) 2 3))",
            "(2 3)",
        ),
        ("(funcall (fdefinition '(setf cmp2-f)) 4 5)", "(4 5)"),
        ("(funcall #'cmp2-f 8)", "9"),
        ("(progn (setf (fdefinition '(setf cmp2-f)) #'list) t)", "T"),
        ("(funcall #'(setf cmp2-f) 6 7)", "(6 7)"),
        ("(progn (fmakunbound '(setf cmp2-f)) t)", "T"),
        ("(fboundp '(setf cmp2-f))", "NIL"),
        ("(funcall #'cmp2-f 8)", "9"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn standard_setf_car_is_fbound_and_updates_a_cons() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime.eval("(list (fboundp '(setf car)) (let ((cell (list 1))) (list (funcall #'(setf car) 2 cell) cell)))")
        .unwrap_or_else(|error| panic!("SETF CAR: {error}"));
    assert_eq!(runtime.format_result(value), "(T (2 (2)))");
}

#[test]
fn malformed_setf_function_names_are_rejected() {
    for source in [
        "(fboundp '(setf))",
        "(fboundp '(setf car cdr))",
        "(fmakunbound '(setf))",
        "(fmakunbound '(setf car cdr))",
    ] {
        let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn undefined_function_names_signal_undefined_function_with_the_name() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(progn (defstruct ro (x 1 :read-only t)) t)", "T"),
        (
            "(handler-case (setf (ro-x (make-ro)) 2) (undefined-function (c) (equal (cell-error-name c) '(setf ro-x))))",
            "T",
        ),
        (
            "(handler-case #'(setf no-setter) (undefined-function (c) (equal (cell-error-name c) '(setf no-setter))))",
            "T",
        ),
        (
            "(handler-case (fdefinition 'no-function) (undefined-function (c) (cell-error-name c)))",
            "COMMON-LISP-USER:NO-FUNCTION",
        ),
        ("(progn (defun (setf ro-x) (v o) (list v (ro-x o))) t)", "T"),
        ("(setf (ro-x (make-ro)) 2)", "(2 1)"),
        (
            "(progn (defsetf head (c) (v) `(progn (rplaca ,c ,v) ,v)) t)",
            "T",
        ),
        ("(let ((c (list 1))) (list (setf (head c) 2) c))", "(2 (2))"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
