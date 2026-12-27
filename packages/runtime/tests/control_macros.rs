//! CLHS conformance of the control macros.
use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for &(source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn loop_duplicate_variables_signal_during_expansion_and_when_compiled()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (macroexpand-1 '(loop for x from 1 for x from 2)) (program-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-case (macroexpand-1 '(loop with x = 1 and x = 2)) (program-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-case (macroexpand-1 '(loop for (x x) in '((1 2)))) (program-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-case (macroexpand-1 '(loop for x from 1 sum x into x)) (program-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(handler-case (eval '(loop for x from 1 for x from 2)) (program-error () :caught))",
            ":CAUGHT",
        ),
        (
            "(funcall (compile nil '(lambda () (handler-case (loop for x from 1 for x from 2) (program-error () :caught)))))",
            ":CAUGHT",
        ),
        (
            "(loop for x from 1 to 3 sum x into total count x into total finally (return total))",
            "9",
        ),
        (
            "(loop with x = 1 for y from 1 to 2 collect (+ x y))",
            "(2 3)",
        ),
    ])
}

#[test]
fn compile_reports_deferred_macro_errors_and_restores_dynamic_bindings()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn (defvar *v* 1) (defmacro bad2 () (let ((*v* 2)) (error \"boom\"))) (compile nil '(lambda () (bad2))) *v*)",
            "1",
        ),
        (
            "(multiple-value-bind (f warnings failure) (compile nil '(lambda () (bad2))) (list (functionp f) warnings failure (handler-case (funcall f) (error () :caught))))",
            "(T T T :CAUGHT)",
        ),
        (
            "(multiple-value-bind (f warnings failure) (compile nil '(lambda () 42)) (list (funcall f) warnings failure))",
            "(42 NIL NIL)",
        ),
    ])
}

#[test]
fn compile_defers_user_macro_condition_until_call() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn (defmacro fail-at-expansion () (error 'type-error :datum 42 :expected-type 'symbol)) \
         (let ((f (compile nil '(lambda () (fail-at-expansion))))) \
           (handler-case (funcall f) (type-error (c) (type-error-datum c)))))",
            "42",
        ),
        (
            "(handler-case (compile nil '(lambda () (fail-at-expansion))) \
              (type-error (c) (type-error-datum c)))",
            "42",
        ),
        (
            "(progn (defvar *local-macro-condition* nil) \
              (let ((f (compile nil '(lambda () \
                (macrolet ((local-failure () \
                  (setq *local-macro-condition* (make-condition 'type-error :datum 17 :expected-type 'symbol)) \
                  (error *local-macro-condition*))) \
                  (local-failure)))))) \
              (handler-case (funcall f) \
                (type-error (c) (list (eq c *local-macro-condition*) (type-error-datum c))))))",
            "(T 17)",
        ),
    ])
}

#[test]
fn fasl_load_with_pass_runner_defers_function_errors_and_propagates_load_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let runs = std::rc::Rc::new(std::cell::Cell::new(0));
    let runner_runs = runs.clone();
    let mut runtime = ncl_runtime::Runtime::with_options_and_pass_runner(
        ncl_runtime::RuntimeOptions::default(),
        move |passes, module| {
            runner_runs.set(runner_runs.get() + 1);
            passes.run(module)
        },
    )?;
    let source =
        std::env::temp_dir().join(format!("ncl-fasl-pass-runner-{}.lisp", std::process::id()));
    std::fs::write(
        &source,
        "(defun deferred-pass-runner () (loop for x from 1 for x from 2))\n\
         (defvar *after-pass-runner-fasl* 42)",
    )?;
    let (fasl, failure) = runtime.compile_file(&source)?;
    assert!(!failure);
    let runs_before_load = runs.get();
    runtime.load_file(&fasl)?;
    assert!(runs.get() > runs_before_load);
    let result = runtime.eval(
        "(list *after-pass-runner-fasl* \
          (handler-case (progn (deferred-pass-runner) nil) (program-error () :caught)))",
    )?;
    assert_eq!(runtime.format_result(result), "(42 :CAUGHT)");

    std::fs::write(&source, "(error \"fasl load failure\")")?;
    runtime.compile_file(&source)?;
    assert!(runtime.load_file(&fasl).is_err());
    std::fs::remove_file(&source)?;
    std::fs::remove_file(&fasl)?;
    Ok(())
}

#[test]
fn psetq_returns_nil() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((x 1) (y 2)) (list (psetq x y y x) x y))",
            "(NIL 2 1)",
        ),
        ("(psetq)", "NIL"),
    ])
}

#[test]
fn a_labels_function_names_itself_by_identity() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(labels ((f () #'f)) (eq (f) #'f))", "T"),
        (
            "(let ((x (labels ((f () #'f)) #'f))) (eq x (funcall x)))",
            "T",
        ),
        (
            "(let ((n 0)) (labels ((f (k) (incf n) (if (= k 0) (list n #'f) (f (- k 1))))) (let ((r (f 3))) (list (first r) (eq (second r) #'f)))))",
            "(4 T)",
        ),
        (
            "(labels ((ev (n) (if (= n 0) t (od (- n 1)))) (od (n) (if (= n 0) nil (ev (- n 1))))) (list (ev 4) (od 4)))",
            "(T NIL)",
        ),
    ])
}

#[test]
fn labels_functions_call_the_local_functions_around_them() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(flet ((g (x) (* x 10))) (labels ((f (n) (if (= n 0) (g 4) (f (- n 1))))) (f 2)))",
            "40",
        ),
        (
            "(let ((base 100)) (flet ((g (x) (+ x base))) (labels ((ev (n) (if (= n 0) (g 1) (od (- n 1)))) (od (n) (if (= n 0) (+ base (g 2)) (ev (- n 1))))) (list (ev 2) (ev 1)))))",
            "(101 202)",
        ),
        (
            "(labels ((g () #'g)) (labels ((f (k) (if (= k 0) (list (g) #'f) (f (- k 1))))) (let ((r (f 1))) (list (eq (first r) #'g) (eq (second r) #'f)))))",
            "(T T)",
        ),
    ])
}

#[test]
fn setq_without_pairs_returns_nil() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(setq)", "NIL"),
        ("(let ((x 1)) (list (setq) x))", "(NIL 1)"),
    ])
}

#[test]
fn dolist_binds_the_variable_to_nil_for_the_result_form() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        ("(dolist (e '(a b c) e))", "NIL"),
        ("(dolist (e '() (list e 1)))", "(NIL 1)"),
        (
            "(let ((n 0)) (dolist (e '(1 2 3) n) (setq n (+ n e))))",
            "6",
        ),
    ])
}

#[test]
fn prog_and_prog_star_accept_declarations() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(prog ((z 10)) (declare (special z)) (return (symbol-value 'z)))",
            "10",
        ),
        (
            "(prog* ((z 10) (w z)) (declare (special z)) (return (list w (symbol-value 'z))))",
            "(10 10)",
        ),
        ("(prog () (declare) (go end) end (return 1))", "1"),
    ])
}

#[test]
fn nth_value_evaluates_its_index() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(nth-value (+ 1 1) (values 1 2 3))", "3"),
        ("(nth-value 0 (values 1 2))", "1"),
        ("(nth-value 5 (values 1 2))", "NIL"),
        (
            "(let ((order '())) (nth-value (progn (push :n order) 0) (progn (push :form order) 1)) order)",
            "(:FORM :N)",
        ),
    ])
}

#[test]
fn a_cond_clause_without_body_evaluates_its_test_once() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(let ((i 0)) (list (cond ((incf i))) i))", "(1 1)"),
        (
            "(let ((i 0)) (list (cond ((progn (incf i) nil)) ((incf i 10))) i))",
            "(11 11)",
        ),
        ("(multiple-value-list (cond ((values 'a 'b 'c))))", "(A)"),
        (
            "(multiple-value-list (cond (t (values 'a 'b 'c))))",
            "(A B C)",
        ),
        ("(cond (nil) (nil))", "NIL"),
    ])
}

#[test]
fn only_case_has_a_default_clause() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(ecase 'otherwise (otherwise 1))", "1"),
        ("(let ((k 'otherwise)) (ccase k (otherwise 1)))", "1"),
        (
            "(handler-case (ecase 2 (otherwise 1)) (type-error () :te))",
            ":TE",
        ),
        (
            "(let ((k 2)) (handler-case (ccase k (otherwise 1)) (type-error () :te)))",
            ":TE",
        ),
        ("(handler-case (ecase 2 (t 1)) (type-error () :te))", ":TE"),
        ("(ecase 't (t 1))", "1"),
        ("(case 2 (otherwise 1))", "1"),
        ("(case 2 (t 1))", "1"),
        ("(eval (list 'case 2 (list 't 1)))", "1"),
    ])
}

#[test]
fn nil_as_the_head_of_a_case_clause_is_an_empty_key_list() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        ("(case nil (nil 'a) (t 'b))", "B"),
        ("(case nil ((nil) 'a) (t 'b))", "A"),
        (
            "(handler-case (ecase nil (nil 'a) (1 'b)) \
               (type-error (c) (list (type-error-datum c) (type-error-expected-type c))))",
            "(NIL (MEMBER 1))",
        ),
        (
            "(let ((x nil)) (handler-case (ccase x (nil 'a)) (type-error () :te)))",
            ":TE",
        ),
    ])
}

#[test]
fn eval_when_accepts_the_deprecated_situations() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(eval-when (eval) 1)", "1"),
        ("(eval-when (compile) 1)", "NIL"),
        (
            "(let ((x 0)) (list (eval-when (eval) (setq x 1)) x))",
            "(1 1)",
        ),
        (
            "(let ((x 0)) (list (eval-when (compile) (setq x 1)) x))",
            "(NIL 0)",
        ),
        (
            "(let ((x 0)) (list (eval-when (load) (setq x 1)) x))",
            "(NIL 0)",
        ),
    ])
}

#[test]
fn etypecase_and_ctypecase_signal_type_error() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (etypecase 5 (symbol 1)) (type-error (c) (type-error-datum c)))",
            "5",
        ),
        (
            "(let ((x 5)) (handler-case (ctypecase x (symbol 1)) (type-error (c) (type-error-datum c))))",
            "5",
        ),
        (
            "(handler-case (etypecase 5 (symbol 1) (string 2)) (type-error (c) (type-error-expected-type c)))",
            "(OR SYMBOL STRING)",
        ),
    ])
}

#[test]
fn etypecase_survives_moving_collection() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(handler-case (etypecase (list 5) (symbol (list 1)) (string (list 2))) (type-error (c) (type-error-datum c)))",
    )?;
    assert_eq!(runtime.format_result(value), "(5)");
    Ok(())
}

#[test]
fn handler_case_clauses_run_after_the_protected_form_unwinds()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((log nil)) (handler-case (unwind-protect (error \"a\") (push :cleanup log)) (error () (push :clause log))) log)",
            "(:CLAUSE :CLEANUP)",
        ),
        (
            "(progn (defvar *depth* 0) (handler-case (let ((*depth* 1)) (error \"a\")) (error () *depth*)))",
            "0",
        ),
        (
            "(list 1 (handler-case (error \"a\") (error () 2)) 3)",
            "(1 2 3)",
        ),
        (
            "(multiple-value-list (handler-case (error \"a\") (error () (values 1 2))))",
            "(1 2)",
        ),
        (
            "(multiple-value-list (handler-case (values 1 2) (error () 3)))",
            "(1 2)",
        ),
    ])
}

#[test]
fn handler_case_observes_progv_restoration() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn (defparameter *rt-progv* 1) (handler-case (progv '(*rt-progv*) '(2) (funcall (compile nil '(lambda () (car 9))))) (type-error () *rt-progv*)))",
            "1",
        ),
        (
            "(progn (defparameter *rt-progv-ran* nil) (list (handler-case (progv '(*rt-progv*) '(2) (funcall (compile nil '(lambda () (setq *rt-progv-ran* t) (car 9))))) (type-error () *rt-progv*)) *rt-progv-ran*))",
            "(1 T)",
        ),
    ])
}

#[test]
fn handler_case_no_error_runs_outside_the_handlers() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (values 1 2) (error () :clause) (:no-error (a b) (list b a)))",
            "(2 1)",
        ),
        (
            "(handler-case (error \"a\") (error () :clause) (:no-error (a) a))",
            ":CLAUSE",
        ),
        (
            "(handler-case (handler-case 1 (error () :inner) (:no-error (a) (declare (ignore a)) (error \"b\"))) (error () :outer))",
            ":OUTER",
        ),
    ])
}

#[test]
fn clause_bodies_accept_declarations() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (error \"a\") (error (c) (declare (ignore c)) :done))",
            ":DONE",
        ),
        (
            "(handler-case (error \"a\") (error (c) (declare (ignore c))))",
            "NIL",
        ),
        (
            "(handler-case (error \"a\") (error () (declare (optimize speed)) :done))",
            ":DONE",
        ),
        (
            "(restart-case (invoke-restart 'r 1) (r (x) (declare (type integer x)) x))",
            "1",
        ),
        (
            "(restart-case (invoke-restart 'r 1) (r (x) (declare (ignore x))))",
            "NIL",
        ),
    ])
}

#[test]
fn ccase_stores_the_value_into_its_place_and_tests_again() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(let ((x 1)) (handler-bind ((type-error (lambda (c) (store-value 7 c)))) (list (ccase x (7 :good)) x)))",
            "(:GOOD 7)",
        ),
        (
            "(let ((x (list 1)) (seen nil)) (handler-bind ((type-error (lambda (c) (push (type-error-datum c) seen) (store-value (+ (type-error-datum c) 1) c)))) (list (ccase (car x) (3 :three)) x (reverse seen))))",
            "(:THREE (3) (1 2))",
        ),
        (
            "(let ((x 1)) (handler-case (ccase x (7 :good)) (type-error (c) (list (type-error-datum c) (type-error-expected-type c)))))",
            "(1 (MEMBER 7))",
        ),
    ])
}

#[test]
fn ctypecase_stores_the_value_into_its_place_and_tests_again()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((x 1)) (handler-bind ((type-error (lambda (c) (store-value 'a c)))) (list (ctypecase x (symbol :good) (float :bad)) x)))",
            "(:GOOD A)",
        ),
        (
            "(let ((x (list 1)) (seen nil)) (handler-bind ((type-error (lambda (c) (push (type-error-datum c) seen) (store-value (if (rest seen) \"s\" 2.0) c)))) (list (ctypecase (car x) (string :string)) x (reverse seen))))",
            "(:STRING (\"s\") (1 2.0))",
        ),
        (
            "(let ((x 1)) (handler-case (ctypecase x (symbol 1) (string 2)) (type-error (c) (list (type-error-datum c) (type-error-expected-type c)))))",
            "(1 (OR SYMBOL STRING))",
        ),
    ])
}

#[test]
fn ctypecase_correction_survives_gc_stress() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let ((x (list 1))) (handler-bind ((type-error (lambda (c) (store-value 'a c)))) (list (ctypecase (car x) (symbol :good)) x)))",
    )?;
    assert_eq!(runtime.format_result(value), "(:GOOD (A))");
    Ok(())
}

#[test]
fn ccase_correction_survives_gc_stress() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let ((x (list 1))) (handler-bind ((type-error (lambda (c) (store-value 7 c)))) (list (ccase (car x) (7 (handler-case (error \"a\") (error (e) (declare (ignore e)) :good)))) x)))",
    )?;
    assert_eq!(runtime.format_result(value), "(:GOOD (7))");
    Ok(())
}
