//! `DEFINE-SYMBOL-MACRO`: references, assignments, expansion, and shadowing.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// `g` and `h` stand for the first two elements of `*c*`.
const PLACES: &str = "(defvar *c* (list 1 2 3)) \
    (define-symbol-macro g (car *c*)) \
    (define-symbol-macro h (cadr *c*)) \
    (define-symbol-macro alias g) \
    (define-symbol-macro five 5) \
    (defmacro expansion (form &environment environment) \
      `(quote ,(multiple-value-list (macroexpand-1 form environment))))";

fn failures(runtime: &mut Runtime, cases: &[(&str, &str)]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|(source, expected)| {
            let observed = match runtime.eval(source) {
                Ok(value) => runtime.format_result(value),
                Err(error) => error.to_string(),
            };
            (observed != *expected).then(|| format!("{source}: {observed}, not {expected}"))
        })
        .collect()
}

/// Check each case with `*c*` holding `(1 2 3)`.
fn check(cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(PLACES)?;
    let mut failed = Vec::new();
    for case in cases {
        runtime.eval("(setq *c* (list 1 2 3))")?;
        failed.extend(failures(&mut runtime, std::slice::from_ref(case)));
    }
    assert!(failed.is_empty(), "{}", failed.join("; "));
    Ok(())
}

#[test]
fn a_reference_is_replaced_by_the_expansion() -> TestResult {
    check(&[
        ("g", "1"),
        ("(list g alias five)", "(1 1 5)"),
        (
            "(progn (define-symbol-macro nothing nil) (list nothing))",
            "(NIL)",
        ),
        (
            "(progn (define-symbol-macro again 1) (define-symbol-macro again 2) (eval 'again))",
            "2",
        ),
        (
            "(progn (define-symbol-macro next (incf (car *c*))) (eval '(list next next *c*)))",
            "(2 3 (3 2 3))",
        ),
        (
            "(progn (defun read-g () g) (setq *c* (list 7)) (read-g))",
            "7",
        ),
    ])
}

#[test]
fn the_expansion_is_expanded_where_the_reference_is() -> TestResult {
    check(&[
        ("(define-symbol-macro free (m x))", "FREE"),
        (
            "(let ((x 3)) (macrolet ((m (y) `(list ,y ,y))) free))",
            "(3 3)",
        ),
        ("(let ((x 4)) (flet ((m (y) (* y y))) free))", "16"),
        (
            "(symbol-macrolet ((x g)) (let ((g 9)) (list x (setf x 8) x g *c*)))",
            "(9 8 8 8 (1 2 3))",
        ),
        (
            "(symbol-macrolet ((x (list g))) (list x (let ((g 9)) x)))",
            "((1) (9))",
        ),
        (
            "(symbol-macrolet ((a 1)) (symbol-macrolet ((b a)) (list b (let ((a 2)) (incf b) b))))",
            "(1 3)",
        ),
        ("(symbol-macrolet ((g 7) (x g)) x)", "7"),
    ])
}

#[test]
fn an_assignment_stores_into_the_expansion() -> TestResult {
    check(&[
        ("(list (setq g 5) *c*)", "(5 (5 2 3))"),
        ("(list (setq g 5 h 6) *c*)", "(6 (5 6 3))"),
        ("(list (setf g 5) *c*)", "(5 (5 2 3))"),
        ("(list (setf alias 5) *c*)", "(5 (5 2 3))"),
        ("(list (setf (the integer g) 5) *c*)", "(5 (5 2 3))"),
        ("(list (incf g 10) (decf h) *c*)", "(11 1 (11 1 3))"),
        ("(progn (push 0 g) (cdr g))", "1"),
        ("(progn (psetq g h h g) *c*)", "(2 1 3)"),
        ("(progn (rotatef g h) *c*)", "(2 1 3)"),
        (
            "(list (multiple-value-setq (g h) (values 7 8)) *c*)",
            "(7 (7 8 3))",
        ),
        ("(progn (setf (values g h) (values 7 8)) *c*)", "(7 8 3)"),
        (
            "(progn (defmacro store (place value) `(setf ,place ,value)) (eval '(store g 9)) *c*)",
            "(9 2 3)",
        ),
    ])
}

#[test]
fn the_example_of_the_standard_holds() -> TestResult {
    let mut runtime = Runtime::new()?;
    let failed = failures(
        &mut runtime,
        &[
            ("(defvar *things* (list 'alpha 'beta 'gamma))", "*THINGS*"),
            ("(define-symbol-macro thing1 (first *things*))", "THING1"),
            ("(define-symbol-macro thing2 (second *things*))", "THING2"),
            ("(define-symbol-macro thing3 (third *things*))", "THING3"),
            ("thing1", "ALPHA"),
            ("(setq thing1 'one)", "ONE"),
            ("*things*", "(ONE BETA GAMMA)"),
            (
                "(multiple-value-setq (thing2 thing3) (values 'two 'three))",
                "TWO",
            ),
            ("thing3", "THREE"),
            ("*things*", "(ONE TWO THREE)"),
            ("(list thing2 (let ((thing2 2)) thing2))", "(TWO 2)"),
        ],
    );
    assert!(failed.is_empty(), "{}", failed.join("; "));
    Ok(())
}

#[test]
fn a_variable_hides_the_definition() -> TestResult {
    check(&[
        ("(list (let ((g 9)) g) g)", "(9 1)"),
        (
            "(list (let ((g 9)) (setq g 10) (setf g (+ g 1)) (incf g) g) *c*)",
            "(12 (1 2 3))",
        ),
        ("(let ((g (+ g 1)) (y g)) (list g y))", "(2 1)"),
        (
            "(let* ((y g) (g 9) (z g)) (setf g 8) (list y g z))",
            "(1 8 9)",
        ),
        ("(list ((lambda (g) (setf g (+ g 1)) g) 9) g)", "(10 1)"),
        (
            "((lambda (&optional (y g) (g y) &key (z g)) (setf g 8) (list y g z)))",
            "(1 8 1)",
        ),
        (
            "(list (flet ((f (g) (incf g) g)) (f 9)) (labels ((f (&aux (g 5)) (incf g) g)) (f)) *c*)",
            "(10 6 (1 2 3))",
        ),
        (
            "(list (let ((sum 0)) (dolist (g '(4 5) sum) (incf sum g))) \
                   (multiple-value-bind (g h) (values 6 7) (rotatef g h) (list g h)) \
                   (destructuring-bind (g . h) '(8 . 9) (psetq g h h g) (list g h)) \
                   *c*)",
            "(9 (7 6) (9 8) (1 2 3))",
        ),
        (
            "(list (funcall (let ((g 9)) (lambda () (setf g 5) g))) *c*)",
            "(5 (1 2 3))",
        ),
    ])
}

#[test]
fn a_local_symbol_macro_hides_the_definition() -> TestResult {
    check(&[
        (
            "(list (symbol-macrolet ((g (caddr *c*))) (setf g 8) g) g *c*)",
            "(8 1 (1 2 8))",
        ),
        (
            "(let ((g 9)) (symbol-macrolet ((g (cadr *c*))) (setf g 8) (list g *c*)))",
            "(8 (1 8 3))",
        ),
        (
            "(symbol-macrolet ((g (cadr *c*))) (let ((g 9)) (setf g 8) (list g *c*)))",
            "(8 (1 2 3))",
        ),
        (
            "(symbol-macrolet ((x g)) (setf x 8) (list x *c*))",
            "(8 (8 2 3))",
        ),
    ])
}

#[test]
fn macroexpand_follows_the_definition_and_its_shadowing() -> TestResult {
    check(&[
        ("(multiple-value-list (macroexpand-1 'alias))", "(G T)"),
        (
            "(multiple-value-list (macroexpand 'alias))",
            "((CAR *C*) T)",
        ),
        ("(expansion g)", "((CAR *C*) T)"),
        ("(let ((y 1)) (list y (expansion g)))", "(1 ((CAR *C*) T))"),
        ("(let ((g 1)) (list g (expansion g)))", "(1 (G NIL))"),
        ("(let* ((g 1)) (list g (expansion g)))", "(1 (G NIL))"),
        ("((lambda (g) (list g (expansion g))) 1)", "(1 (G NIL))"),
        ("(let ((*c* nil)) (expansion *c*))", "(*C* NIL)"),
        ("(symbol-macrolet ((g 1)) (expansion g))", "(1 T)"),
        (
            "(symbol-macrolet ((g 1)) (let ((g 2)) (list g (expansion g))))",
            "(2 (G NIL))",
        ),
        (
            "(let ((g 2)) (symbol-macrolet ((g 1)) (expansion g)))",
            "(1 T)",
        ),
        ("(progn (let ((g 2)) g) (expansion g))", "((CAR *C*) T)"),
        ("(progn ((lambda (g) g) 2) (expansion g))", "((CAR *C*) T)"),
    ])
}

#[test]
fn a_property_of_a_program_defines_no_symbol_macro() -> TestResult {
    check(&[
        ("(setf (get 'plain 'symbol-macro) 1)", "1"),
        (
            "(multiple-value-list (macroexpand-1 'plain))",
            "(PLAIN NIL)",
        ),
        ("(progn (defparameter plain 2) (eval 'plain))", "2"),
    ])
}

#[test]
fn a_global_variable_cannot_become_a_symbol_macro() -> TestResult {
    let rejected = |name: &str| {
        format!(
            "(handler-case (eval '(define-symbol-macro {name} 1)) (program-error () :rejected))"
        )
    };
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *variable* 1) (defconstant constant 1)")?;
    for name in [
        "*variable*",
        "constant",
        "*print-base*",
        ":keyword",
        "t",
        "nil",
    ] {
        let source = rejected(name);
        let value = runtime.eval(&source)?;
        assert_eq!(runtime.format_result(value), ":REJECTED", "{source}");
    }
    let value = runtime.eval(
        "(list *variable* constant \
               (handler-case (define-symbol-macro constant 1) (program-error () :rejected)) \
               (when nil (define-symbol-macro constant 1)))",
    )?;
    assert_eq!(runtime.format_result(value), "(1 1 :REJECTED NIL)");
    Ok(())
}

#[test]
fn an_expansion_that_is_no_place_is_not_assigned() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(PLACES)?;
    runtime.eval("(define-symbol-macro itself itself) (define-symbol-macro grows (car grows))")?;
    for (source, expected) in [
        ("(setq five 1)", "is a symbol macro and cannot be assigned"),
        ("(setf five 1)", ""),
        (
            "(setq itself 1)",
            "a symbol macro expansion cannot be assigned",
        ),
        ("itself", "expansion limit exceeded"),
        ("(list itself)", "expansion limit exceeded"),
        ("grows", "expansion limit exceeded"),
        ("(setq grows 1)", "expansion limit exceeded"),
        (
            "(symbol-macrolet ((a (list b)) (b (list a))) a)",
            "expansion limit exceeded",
        ),
    ] {
        let error = runtime
            .eval(source)
            .err()
            .ok_or_else(|| format!("{source} succeeded"))?
            .to_string();
        assert!(error.to_lowercase().contains(expected), "{source}: {error}");
    }
    let value = runtime.eval("(list five *c*)")?;
    assert_eq!(runtime.format_result(value), "(5 (1 2 3))");
    Ok(())
}

#[test]
fn global_symbol_macros_survive_a_collection_at_every_allocation() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(PLACES)?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(define-symbol-macro last-one (caddr *c*)) \
         (list (setq g 5) (incf last-one) (let ((g 9)) (setf g 8) (expansion g)) (expansion g) *c*)",
    )?;
    runtime.set_gc_stress(false);
    assert_eq!(
        runtime.format_result(value),
        "(5 4 (G NIL) ((CAR *C*) T) (5 2 4))"
    );
    Ok(())
}
