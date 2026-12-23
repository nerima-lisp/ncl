//! Integration tests for the `setf` places whose store depends on another
//! place, a function name, or an array setter.

use ncl_runtime::Runtime;

fn eval(runtime: &mut Runtime, source: &str) -> String {
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    runtime.format_result(value)
}

fn check(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in forms {
        assert_eq!(eval(&mut runtime, source), *expected, "{source}");
    }
}

/// Check forms that call `(note event value)`, which records `event` in
/// `*events*` and returns `value`. `*events*` is empty before each form.
fn check_events(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    eval(&mut runtime, "(progn (defparameter *events* nil) t)");
    eval(
        &mut runtime,
        "(progn (defun note (event value) (setq *events* (append *events* (list event))) value) t)",
    );
    for (source, expected) in forms {
        eval(&mut runtime, "(setq *events* nil)");
        assert_eq!(eval(&mut runtime, source), *expected, "{source}");
    }
}

#[test]
fn ldb_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[
        (
            "(let ((x (list 240)))
               (list (setf (ldb (note :byte (byte 4 0)) (car (note :place x))) (note :value 3))
                     *events* x))",
            "(3 (:BYTE :PLACE :VALUE) (243))",
        ),
        (
            "(let ((x (list 241)))
               (list (incf (ldb (note :byte (byte 4 0)) (car (note :place x))) (note :delta 2))
                     *events* x))",
            "(3 (:BYTE :PLACE :DELTA) (243))",
        ),
    ]);
}

#[test]
fn mask_field_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[(
        "(let ((x (list 255)))
           (list (setf (mask-field (note :byte (byte 4 4)) (car (note :place x))) (note :value 32))
                 *events* x))",
        "(32 (:BYTE :PLACE :VALUE) (47))",
    )]);
}

#[test]
fn getf_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[
        (
            "(let ((x (list (list :a 1 :b 2))))
               (list (setf (getf (car (note :place x)) (note :indicator :b) (note :default 0))
                           (note :value 5))
                     *events* x))",
            "(5 (:PLACE :INDICATOR :DEFAULT :VALUE) ((:A 1 :B 5)))",
        ),
        (
            "(let ((x (list nil)))
               (push (note :item 1) (getf (car (note :place x)) (note :indicator :k)))
               (list *events* x))",
            "((:ITEM :PLACE :INDICATOR) ((:K (1))))",
        ),
    ]);
}

#[test]
fn getf_reads_the_property_list_after_the_value_form() {
    check(&[(
        "(let ((p (list :a 1))) (setf (getf p :b) (progn (setq p (list :c 3)) 2)) p)",
        "(:B 2 :C 3)",
    )]);
}

#[test]
fn values_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[(
        "(let ((x (list 1)) (y (list 2)))
           (list (multiple-value-list
                   (setf (values (car (note :first x)) (car (note :second y)))
                         (progn (note :values nil) (values 3 4))))
                 *events* x y))",
        "((3 4) (:FIRST :SECOND :VALUES) (3) (4))",
    )]);
}

#[test]
fn apply_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[(
        "(let ((a (make-array '(2 2) :initial-element 0)))
           (list (setf (apply #'aref (note :array a) (note :row 1) (note :rest (list 0)))
                       (note :value 7))
                 *events* (aref a 1 0)))",
        "(7 (:ARRAY :ROW :REST :VALUE) 7)",
    )]);
}

#[test]
fn bit_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[(
        "(let ((a (make-array '(2 3) :element-type 'bit :initial-element 0)))
           (list (setf (bit (note :array a) (note :row 1) (note :column 2)) (note :value 1))
                 *events* (bit a 1 2) (bit a 1 1)))",
        "(1 (:ARRAY :ROW :COLUMN :VALUE) 1 0)",
    )]);
}

#[test]
fn row_major_aref_evaluates_its_subforms_once_from_left_to_right() {
    check_events(&[(
        "(let ((a (make-array '(2 2) :initial-element 0)))
           (list (setf (row-major-aref (note :array a) (note :index 2)) (note :value 7))
                 *events* (aref a 1 0)))",
        "(7 (:ARRAY :INDEX :VALUE) 7)",
    )]);
}

#[test]
fn fill_pointer_evaluates_its_subform_once_before_the_value() {
    check_events(&[(
        "(let ((v (make-array 4 :initial-element 0 :fill-pointer 2)))
           (list (setf (fill-pointer (note :vector v)) (note :value 3))
                 *events* (fill-pointer v)))",
        "(3 (:VECTOR :VALUE) 3)",
    )]);
}

#[test]
fn symbol_function_evaluates_its_subform_once_before_the_value() {
    check_events(&[(
        "(list (functionp (setf (symbol-function (note :symbol 'n3-function))
                                (note :value (lambda (x) (list x :called)))))
               *events* (funcall 'n3-function 9))",
        "(T (:SYMBOL :VALUE) (9 :CALLED))",
    )]);
}

#[test]
fn symbol_plist_evaluates_its_subform_once_before_the_value() {
    check_events(&[(
        "(list (setf (symbol-plist (note :symbol 'n3-plist)) (note :value (list :a 1)))
               *events* (symbol-plist 'n3-plist))",
        "((:A 1) (:SYMBOL :VALUE) (:A 1))",
    )]);
}

#[test]
fn nested_places_store_through_the_inner_place() {
    check(&[
        ("(let ((x 0)) (setf (ldb (byte 4 0) x) 3) x)", "3"),
        (
            "(let ((p (list :a 1))) (list (setf (getf p :b) 2) p))",
            "(2 (:B 2 :A 1))",
        ),
        (
            "(let ((p (list :a :b :c 1))) (setf (getf p :b) 9) p)",
            "(:B 9 :A :B :C 1)",
        ),
        (
            "(let ((p (list :a 1 :b 2 :c 3))) (setf (getf p :c) 4) p)",
            "(:A 1 :B 2 :C 4)",
        ),
        ("(let ((p nil)) (incf (getf p :n 10) 5) p)", "(:N 15)"),
        (
            "(let ((x (list (list :n 0)))) (setf (ldb (byte 4 4) (getf (car x) :n)) 2) x)",
            "((:N 32))",
        ),
        (
            "(let ((x (list 0)))
               (symbol-macrolet ((n (car x))) (setf (ldb (byte 4 0) n) 5))
               x)",
            "(5)",
        ),
        (
            "(let ((x 0)) (setf (ldb (byte 4 0) (the integer x)) 6) x)",
            "6",
        ),
    ]);
}

#[test]
fn array_setter_places_work_with_modifying_macros() {
    check(&[
        (
            "(let ((a (make-array 2 :element-type 'bit :initial-contents '(0 1))))
               (rotatef (bit a 0) (bit a 1))
               (list (bit a 0) (bit a 1)))",
            "(1 0)",
        ),
        (
            "(let ((a (make-array '(2 2) :initial-element 1)))
               (list (incf (row-major-aref a 3) 4) (aref a 1 1)))",
            "(5 5)",
        ),
        (
            "(let ((v (make-array 4 :initial-element 0 :fill-pointer 2)))
               (list (decf (fill-pointer v)) (length v)))",
            "(1 1)",
        ),
    ]);
}

#[test]
fn values_places_match_places_and_values_in_order() {
    check(&[
        (
            "(let ((a 1) (b 2))
               (list (multiple-value-list (setf (values a b) 5)) a b))",
            "((5 NIL) 5 NIL)",
        ),
        (
            "(let ((a 1)) (list (multiple-value-list (setf (values a) (values 7 8))) a))",
            "((7) 7)",
        ),
        (
            "(let ((x 0))
               (list (multiple-value-list (setf (values) (progn (setq x 1) (values 1 2)))) x))",
            "(NIL 1)",
        ),
        (
            "(let ((a 0) (b 0) (c 0)) (setf (values (values a b) c) (values 1 2)) (list a b c))",
            "(1 NIL 2)",
        ),
        (
            "(let ((a 1) (b 2)) (setf (values a b) (values b a)) (list a b))",
            "(2 1)",
        ),
    ]);
}

#[test]
fn parallel_operators_keep_every_value_of_a_values_place() {
    check(&[
        (
            "(let ((a 1) (b 2) (c 3)) (psetf (values a b) (values b c) c a) (list a b c))",
            "(2 3 1)",
        ),
        (
            "(let ((a 1) (b 2) (c 3) (d 4)) (rotatef (values a b) (values c d)) (list a b c d))",
            "(3 4 1 2)",
        ),
        (
            "(let ((a 1) (b 2) (c 3)) (rotatef (values a b) c) (list a b c))",
            "(3 NIL 1)",
        ),
        (
            "(let ((a 1) (b 2) (c 3))
               (list (multiple-value-list (shiftf (values a b) (values b c) (values 8 9))) a b c))",
            "((1 2) 2 8 9)",
        ),
    ]);
}

#[test]
fn defined_expanders_may_have_several_store_variables() {
    check(&[
        (
            "(progn
               (define-setf-expander n3-pair (cell)
                 (let ((c (gensym)) (a (gensym)) (d (gensym)))
                   (values (list c) (list cell) (list a d)
                           (list 'progn (list 'rplaca c a) (list 'rplacd c d) (list 'values a d))
                           (list 'values (list 'car c) (list 'cdr c)))))
               t)",
            "T",
        ),
        (
            "(let ((x (cons 1 2)))
               (list (multiple-value-list (setf (n3-pair x) (values 3 4))) x))",
            "((3 4) (3 . 4))",
        ),
        (
            "(length (nth-value 2 (get-setf-expansion '(values a b))))",
            "2",
        ),
    ]);
}

#[test]
fn apply_places_call_the_setf_function() {
    check(&[
        (
            "(progn
               (defun n3-cell (cell key) (if (eq key :car) (car cell) (cdr cell)))
               (defun (setf n3-cell) (value cell key)
                 (if (eq key :car) (rplaca cell value) (rplacd cell value))
                 value)
               t)",
            "T",
        ),
        (
            "(let ((c (cons 1 2)))
               (list (setf (apply #'n3-cell c '(:car)) 5)
                     (incf (apply #'n3-cell c '(:cdr)))
                     c))",
            "(5 3 (5 . 3))",
        ),
        (
            "(let ((a (make-array 3 :element-type 'bit :initial-element 0)))
               (list (setf (apply #'bit a '(1)) 1)
                     (setf (apply #'sbit a '(2)) 1)
                     (bit a 0) (bit a 1) (bit a 2)))",
            "(1 1 0 1 1)",
        ),
    ]);
}

#[test]
fn malformed_places_are_type_errors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for place in [
        "(ldb (byte 1 0))",
        "(ldb (byte 1 0) x y)",
        "(ldb (byte 1 0) (values x y))",
        "(mask-field (byte 1 0))",
        "(getf x)",
        "(getf x :a 1 2)",
        "(getf (values x y) :a)",
        "(apply #'aref)",
        "(apply 'aref x nil)",
        "(apply #'(setf aref) x nil)",
        "(fill-pointer)",
        "(row-major-aref x)",
        "(symbol-function)",
    ] {
        let source =
            format!("(handler-case (get-setf-expansion '{place}) (type-error () :type-error))");
        assert_eq!(eval(&mut runtime, &source), ":TYPE-ERROR", "{place}");
    }
    for source in [
        "(let ((x 1) (y 2)) (incf (values x y)))",
        "(let ((x nil) (y nil)) (push 1 (values x y)))",
        "(let ((x nil) (y nil)) (pop (values x y)))",
        "(let ((x nil) (y nil)) (remf (values x y) :a))",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn defined_modify_macros_accept_only_places_with_one_store_variable() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    eval(
        &mut runtime,
        "(progn
           (define-modify-macro n3-increment () 1+)
           (defparameter *n3-a* 1)
           (defparameter *n3-b* 2)
           t)",
    );
    for form in [
        "(n3-increment (values *n3-a* *n3-b*))",
        "(n3-increment (values))",
    ] {
        let source = format!("(handler-case (macroexpand-1 '{form}) (type-error () :type-error))");
        assert_eq!(eval(&mut runtime, &source), ":TYPE-ERROR", "{form}");
        assert!(runtime.eval(form).is_err(), "{form}");
        assert_eq!(
            eval(&mut runtime, "(list *n3-a* *n3-b*)"),
            "(1 2)",
            "{form}"
        );
    }
    assert_eq!(
        eval(
            &mut runtime,
            "(list (n3-increment (values *n3-a*)) *n3-a* *n3-b*)",
        ),
        "(2 2 2)"
    );
}

#[test]
fn setters_reject_values_that_the_place_cannot_hold() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for form in [
        "(setf (bit (make-array 2 :element-type 'bit :initial-element 0) 0) 2)",
        "(setf (bit (make-array 2 :initial-element 0) 0) 1)",
        "(setf (row-major-aref (make-array 2 :initial-element 0) 2) 1)",
        "(setf (fill-pointer (make-array 2 :initial-element 0 :fill-pointer 1)) 3)",
        "(setf (fill-pointer (make-array 2 :initial-element 0)) 1)",
        "(setf (symbol-function '(setf n3-rejected)) #'car)",
        "(setf (symbol-function 'n3-rejected) 1)",
        "(let ((x 5)) (setf (getf x :a) 1))",
    ] {
        let source = format!("(handler-case {form} (type-error () :type-error))");
        assert_eq!(eval(&mut runtime, &source), ":TYPE-ERROR", "{form}");
    }
    assert_eq!(eval(&mut runtime, "(fboundp 'n3-rejected)"), "NIL");
}

#[test]
fn compound_places_survive_gc_stress() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    assert_eq!(
        eval(
            &mut runtime,
            "(let ((x (list (list :n 0))) (a 1) (b 2))
               (setf (ldb (byte 4 4) (getf (car x) :n)) 2)
               (rotatef (values a b) (values b a))
               (list x a b))",
        ),
        "(((:N 32)) 2 1)"
    );
}
