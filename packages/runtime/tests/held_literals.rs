//! Objects quoted through `eval` and `compile` keep their identity and attributes.

use ncl_runtime::Runtime;

fn check(forms: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn a_quoted_array_keeps_its_fill_pointer_adjustability_and_identity() {
    check(&[
        (
            "(let ((a (make-array 5 :fill-pointer 2 :adjustable t :initial-element 0)))
               (let ((b (eval (list 'quote a))))
                 (list (eq a b) (length b) (fill-pointer b) (adjustable-array-p b))))",
            "(T 2 2 T)",
        ),
        (
            "(let ((a (make-array 5 :fill-pointer 2 :initial-element 0)))
               (list (length a) (eval (list 'length (list 'quote a)))
                     (funcall (compile nil (list 'lambda nil (list 'length (list 'quote a)))))))",
            "(2 2 2)",
        ),
    ]);
}

#[test]
fn a_quoted_structure_and_hash_table_can_be_evaluated() {
    check(&[
        ("(symbol-name (defstruct held a b))", "\"HELD\""),
        (
            "(let ((s (make-held :a 1))) (list (eq s (eval (list 'quote s))) (held-a (eval (list 'quote s)))))",
            "(T 1)",
        ),
        (
            "(let ((s (make-held :a 2))) (held-a (funcall (compile nil (list 'lambda nil (list 'quote s))))))",
            "2",
        ),
        (
            "(let ((h (make-hash-table))) (eq h (eval (list 'quote h))))",
            "T",
        ),
    ]);
}

#[test]
fn symbol_value_of_nil_and_non_symbols() {
    check(&[
        ("(symbol-value nil)", "NIL"),
        ("(let ((x nil)) (symbol-value x))", "NIL"),
        (
            "(handler-case (symbol-value 1) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "(handler-case (let ((x \"a\")) (symbol-value x)) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]);
}

#[test]
fn a_quoted_list_or_vector_refers_to_the_structure_it_holds() {
    check(&[
        ("(symbol-name (defstruct inner a))", "\"INNER\""),
        (
            "(let ((x (make-inner :a 1)))
               (list (eq x (car (eval (list 'quote (list x)))))
                     (eq x (aref (eval (list 'quote (vector x))) 0))))",
            "(T T)",
        ),
    ]);
}

#[test]
fn eval_and_compile_return_the_quoted_object_itself() {
    check(&[
        (
            "(let* ((a (list 3)) (v (vector a)) (s (copy-seq \"s\")))
               (list (eq v (eval (list 'quote v)))
                     (eq a (eval (list 'aref (list 'quote v) 0)))
                     (eq s (eval (list 'quote s)))
                     (eq v (eval v))
                     (eq a (funcall (compile nil (list 'lambda nil (list 'quote a)))))))",
            "(T T T T T)",
        ),
        (
            "(let* ((g (make-symbol \"G\")) (l (eval (list 'quote (list g g)))))
               (list (eq g (car l)) (eq g (cadr l)) (eq g (eval (list 'quote g)))))",
            "(T T T)",
        ),
    ]);
}

#[test]
fn eval_accepts_function_objects_without_a_global_name() {
    check(&[(
        "(let* ((n 1) (f (lambda (x) (+ x n))))
               (list (eval (list 'funcall f 1))
                     (eq f (eval f))
                     (eq f (eval (list 'quote f)))
                     (funcall (compile nil (list 'lambda nil (list 'funcall f 2))))))",
        "(2 T T 3)",
    )]);
}

#[test]
fn constants_in_a_macrolet_expander_are_converted_by_value() {
    check(&[
        ("(macrolet ((m () (namestring #p\"foo\"))) (m))", "\"foo\""),
        (
            "(let ((x (macrolet ((m () (list 'quote '(#(1 nil t) #*101 1.5 #1=#p\"a\" #1#)))) (m))))
               (list (aref (first x) 0) (aref (first x) 1) (aref (first x) 2)
                     (length (second x)) (bit (second x) 0) (= (third x) 1.5)
                     (namestring (fourth x)) (eq (fourth x) (fifth x))))",
            "(1 NIL T 3 1 T \"a\" T)",
        ),
        ("(macrolet ((m () (aref #2A((1 2) (3 4)) 1 0))) (m))", "3"),
        (
            "(let ((x (macrolet ((m () (list 'quote '(1/3 #c(1 2) 100000000000000000000 #2A((1 2) (3 4)))))) (m))))
               (list (first x) (second x) (third x) (aref (fourth x) 1 0)))",
            "(1/3 #C(1 2) 100000000000000000000 3)",
        ),
    ]);
}

#[test]
fn an_anonymous_function_may_appear_in_a_declared_type() {
    check(&[(
        "(eval (list 'let '((x 1))
                     (list 'declare (list 'type (list 'member (lambda () 1) 1) 'x))
                     'x))",
        "1",
    )]);
}

#[test]
fn a_local_macro_reads_a_symbol_macro_that_names_a_constant() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(symbol-macrolet ((tb '(1))) (macrolet ((m () (car tb))) (m)))",
            "1",
        ),
        (
            r#"(symbol-macrolet ((tb "ab")) (macrolet ((m () (length tb))) (m)))"#,
            "2",
        ),
        (
            "(symbol-macrolet ((tb #(1 2 3))) (macrolet ((m () (svref tb 2))) (m)))",
            "3",
        ),
        (
            "(symbol-macrolet ((tb '((a 1) (b 2)))) (macrolet ((m () (list 'quote (mapcar #'car tb)))) (m)))",
            "(A B)",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
