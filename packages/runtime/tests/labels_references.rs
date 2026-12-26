//! Every way a `labels` function can refer to its siblings (CLHS special operator LABELS).

use ncl_runtime::Runtime;

fn check(runtime: &mut Runtime, forms: &[(&str, &str)]) {
    for (source, expected) in forms {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

/// A runtime whose global `SIB` answers differently from the local ones.
fn runtime() -> Runtime {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    check(
        &mut runtime,
        &[(
            "(progn (defun sib (&rest arguments) (list :global arguments))
                    (defmacro call-sib () '(sib))
                    (defmacro name-sib () '(function sib))
                    :defined)",
            ":DEFINED",
        )],
    );
    runtime
}

/// Check that `body` reaches the local `SIB` from a function defined before
/// it and from one defined after it.
fn check_bodies(cases: &[(&str, &str)]) {
    let mut runtime = runtime();
    for (body, expected) in cases {
        for source in [
            format!("(labels ((f () {body}) (sib () :local) (unused () :unused)) (f))"),
            format!("(labels ((unused () :unused) (sib () :local) (f () {body})) (f))"),
        ] {
            check(&mut runtime, &[(source.as_str(), *expected)]);
        }
    }
}

#[test]
fn calls_and_function_forms_reach_a_sibling() {
    check_bodies(&[
        ("(sib)", ":LOCAL"),
        ("(funcall #'sib)", ":LOCAL"),
        ("(apply #'sib nil)", ":LOCAL"),
        ("(multiple-value-call #'sib)", ":LOCAL"),
        ("(eq #'sib #'sib)", "T"),
        ("(funcall 'sib)", "(:GLOBAL NIL)"),
    ]);
}

#[test]
fn nested_functions_reach_a_sibling() {
    check_bodies(&[
        ("(funcall (lambda () (sib)))", ":LOCAL"),
        (
            "(funcall (funcall (funcall (lambda () (lambda () #'sib)))))",
            ":LOCAL",
        ),
        ("((lambda (x) (list x (sib))) 1)", "(1 :LOCAL)"),
        ("(flet ((g () (sib))) (g))", ":LOCAL"),
        ("(labels ((g () (sib)) (h () (g))) (h))", ":LOCAL"),
        (
            "(flet ((sib () (list :inner (sib)))) (sib))",
            "(:INNER :LOCAL)",
        ),
        (
            "(list (flet ((sib () :inner)) (sib)) (sib))",
            "(:INNER :LOCAL)",
        ),
        ("(labels ((sib () :inner)) (sib))", ":INNER"),
        (
            "(mapcar (lambda (x) (list x (sib))) '(1 2))",
            "((1 :LOCAL) (2 :LOCAL))",
        ),
    ]);
}

#[test]
fn references_that_appear_after_macro_expansion_reach_a_sibling() {
    check_bodies(&[
        ("(call-sib)", ":LOCAL"),
        ("(funcall (name-sib))", ":LOCAL"),
        ("(funcall (lambda () (call-sib)))", ":LOCAL"),
        ("(macrolet ((m () '(sib))) (m))", ":LOCAL"),
        ("(macrolet ((m (name) (list name))) (m sib))", ":LOCAL"),
        ("(macrolet ((m () '(call-sib))) (list (m)))", "(:LOCAL)"),
        ("(symbol-macrolet ((s (sib))) s)", ":LOCAL"),
    ]);
}

#[test]
fn references_inside_control_forms_reach_a_sibling() {
    check_bodies(&[
        ("(if (sib) (sib) nil)", ":LOCAL"),
        ("(if nil nil (sib))", ":LOCAL"),
        ("(let ((x (sib))) x)", ":LOCAL"),
        ("(let ((x nil)) (setq x (sib)) x)", ":LOCAL"),
        ("(block b (return-from b (sib)))", ":LOCAL"),
        (
            "(let ((x nil)) (tagbody (go a) a (setq x (sib))) x)",
            ":LOCAL",
        ),
        ("(catch 'c (throw 'c (sib)))", ":LOCAL"),
        (
            "(let ((x nil)) (unwind-protect nil (setq x (sib))) x)",
            ":LOCAL",
        ),
        ("(multiple-value-prog1 (sib) nil)", ":LOCAL"),
        ("(progv '(*p*) (list (sib)) (symbol-value '*p*))", ":LOCAL"),
        ("(the t (sib))", ":LOCAL"),
        ("(locally (sib))", ":LOCAL"),
        ("(handler-case (error \"e\") (error () (sib)))", ":LOCAL"),
    ]);
}

#[test]
fn default_forms_reach_a_sibling() {
    check(
        &mut runtime(),
        &[
            (
                "(labels ((f (&optional (x (sib))) x) (sib () :local)) (f))",
                ":LOCAL",
            ),
            (
                "(labels ((f (&key (x (sib))) x) (sib () :local)) (f))",
                ":LOCAL",
            ),
            (
                "(labels ((f (&rest r &key (x #'sib)) (list r (funcall x))) (sib () :local)) (f))",
                "(NIL :LOCAL)",
            ),
            (
                "(labels ((f (&aux (x (sib))) x) (sib () :local)) (f))",
                ":LOCAL",
            ),
        ],
    );
}

#[test]
fn mutually_recursive_functions_share_their_captured_variables() {
    check(
        &mut runtime(),
        &[
            (
                "(labels ((a (n) (if (= n 0) :a (b (- n 1))))
                          (b (n) (if (= n 0) :b (c (- n 1))))
                          (c (n) (if (= n 0) :c (a (- n 1)))))
                   (list (a 0) (a 1) (a 2) (a 3) (b 5) (c 4)))",
                "(:A :B :C :A :A :A)",
            ),
            (
                "(let ((n 0))
                   (labels ((f () (bump) (bump) (list n (peek)))
                            (bump () (incf n))
                            (peek () (funcall (lambda () n))))
                     (list (f) (f) n)))",
                "((2 2) (4 4) 4)",
            ),
        ],
    );
}

#[test]
fn sibling_closures_survive_a_collection_at_every_allocation() {
    let mut runtime = runtime();
    check(
        &mut runtime,
        &[(
            "(progn
               (defun permutations (x)
                 (let ((perms (list x)))
                   (labels ((p (n)
                              (if (> n 1)
                                  (do ((j (- n 1) (- j 1)))
                                      ((= j 0) (p (- n 1)))
                                    (p (- n 1))
                                    (f n))))
                            (f (n)
                              (setq x (revloop x n (tail x n)))
                              (push x perms))
                            (revloop (x n y)
                              (if (= n 0) y (revloop (cdr x) (- n 1) (cons (car x) y))))
                            (tail (x n)
                              (if (= n 0) x (tail (cdr x) (- n 1)))))
                     (p (length x))
                     perms)))
               :defined)",
            ":DEFINED",
        )],
    );
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    check(
        &mut runtime,
        &[(
            "(permutations (list 1 2 3))",
            "((3 2 1) (2 3 1) (1 3 2) (3 1 2) (2 1 3) (1 2 3))",
        )],
    );
}
