//! Acceptance tests for compiled conditions and restart behavior.

use ncl_runtime::Runtime;

#[test]
fn compiled_catch_returns_the_thrown_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(let ((f (compile nil '(lambda (p) (the boolean (catch 'tag (if p (throw 'tag nil) t))))))) (list (funcall f t) (funcall f nil)))")
        .unwrap_or_else(|error| panic!("compiled catch: {error}"));
    assert_eq!(runtime.format_result(value), "(NIL T)");
    let value = runtime
        .eval("(let ((f (compile nil '(lambda (p q) (the boolean (catch 'tag (if p (throw 'tag nil) (if q t t)))))))) (list (funcall f t t) (funcall f nil t) (funcall f nil nil)))")
        .unwrap_or_else(|error| panic!("compiled catch with join: {error}"));
    assert_eq!(runtime.format_result(value), "(NIL T T)");
}

fn eval_compiled_zero_arg(runtime: &mut Runtime, lambda: &str) -> String {
    let source = format!("(funcall (compile nil '{lambda}))");
    let value = runtime
        .eval(&source)
        .unwrap_or_else(|error| panic!("compiled form failed: {error}"));
    runtime.format_result(value)
}

#[test]
fn compiled_car_type_error_is_caught_with_its_datum() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_car_c.htm requires TYPE-ERROR for non-lists; f_tp_err.htm preserves the datum.
    // HANDLER-CASE returns the selected clause's value (CLHS m_hand_1.htm).
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (car 1) (type-error (c) (type-error-datum c))))",
        ),
        "1",
    );
}

#[test]
fn compiled_indirect_car_signals_type_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (funcall #'car 5) (type-error (c) (type-error-datum c))))",
        ),
        "5",
    );
}

#[test]
fn compiled_car_of_nil_returns_nil() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_car_c.htm gives (car nil) => NIL.
    assert_eq!(
        eval_compiled_zero_arg(&mut runtime, "(lambda () (car nil))"),
        "NIL",
    );
}

#[test]
fn compiled_local_cons_accessors_shadow_primitives() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for name in ["car", "cdr"] {
        let lambda = format!("(lambda () (flet (({name} (x) x)) ({name} 5)))");
        assert_eq!(eval_compiled_zero_arg(&mut runtime, &lambda), "5", "{name}");
    }
}

#[test]
fn compiled_handler_case_preserves_the_normal_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS m_hand_1.htm evaluates the protected form when no condition is signaled.
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case 3 (type-error () :caught)))",
        ),
        "3",
    );
}

#[test]
fn compiled_car_character_type_error_is_caught() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_car_c.htm requires TYPE-ERROR for any non-list argument; characters are non-lists.
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (car #\\a) \
               (type-error (condition) (characterp (type-error-datum condition)))))",
        ),
        "T",
    );
}

#[test]
fn compiled_cdr_type_error_is_caught_with_its_datum() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_car_c.htm and f_tp_err.htm: CDR signals TYPE-ERROR for non-lists and preserves datum 1.
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (cdr 1) (type-error (c) (type-error-datum c))))",
        ),
        "1",
    );
}

#[test]
fn compiled_car_type_error_preserves_the_expected_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_car_c.htm: CAR accepts a LIST; f_tp_err.htm exposes the expected type.
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (car 1) (type-error (c) (eq (type-error-expected-type c) 'list))))",
        ),
        "T",
    );
}

#[test]
fn nested_compiled_cons_access_preserves_existing_constants_and_expected_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (flet ((probe () (handler-case (cdr 1) \
                 (type-error (c) (list :marker (type-error-expected-type c)))))) (probe)))",
        ),
        "(:MARKER LIST)",
    );
}

#[test]
fn compiled_safe_funcall_arity_error_is_a_catchable_program_error() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    let value = runtime
        .eval(
            "(funcall \
               (compile nil \
                 '(lambda (callee) \
                    (declare (optimize (safety 1))) \
                    (handler-case (funcall callee) \
                      (program-error () :caught)))) \
               #'car)",
        )
        .unwrap_or_else(|error| panic!("compiled safe-call failed: {error}"));

    // CLHS 3.5.1.2: too few arguments in a safe call signal PROGRAM-ERROR.
    assert_eq!(runtime.format_result(value), ":CAUGHT");
}

#[test]
fn compiled_cerror_continue_restart_resumes_the_call() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_cerror.htm: invoking CONTINUE returns from CERROR to the following form.
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-bind ((simple-error (lambda (condition) (continue)))) (cerror \"Continue\" \"compiled restart probe\") :continued))",
        ),
        ":CONTINUED",
    );
}

#[test]
fn compiled_type_error_preserves_heap_datum_under_gc_stress() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(defun sig-gc-probe (x) (handler-case (car x) (type-error (c) (list (type-error-datum c) (type-error-expected-type c)))))")
        .unwrap_or_else(|error| panic!("compile probe: {error}"));
    runtime
        .eval("(compile 'sig-gc-probe)")
        .unwrap_or_else(|error| panic!("compile probe: {error}"));
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime
        .eval("(sig-gc-probe \"datum\")")
        .unwrap_or_else(|error| panic!("compiled type-error: {error}"));
    assert_eq!(runtime.format_result(value), "(\"datum\" LIST)");
}

#[test]
fn compiled_handler_case_selects_the_first_applicable_clause() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS m_hand_1.htm: clauses are searched in textual order.
    for protected in [
        "(car 1)",
        "(error 'type-error :datum 1 :expected-type 'list)",
    ] {
        let lambda =
            format!("(lambda () (handler-case {protected} (type-error () :te) (error () :other)))");
        assert_eq!(
            eval_compiled_zero_arg(&mut runtime, &lambda),
            ":TE",
            "{protected}",
        );
    }
}

#[test]
fn compiled_unhandled_cerror_stops_execution() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    // CLHS f_cerror.htm: CERROR returns only through its CONTINUE restart.
    for source in [
        "(progn (cerror \"go\" \"bad\") :returned)",
        "(handler-bind ((error (lambda (c) c))) (cerror \"go\" \"bad\") :returned)",
    ] {
        assert!(runtime.eval(source).is_err(), "{source}");
    }
}

#[test]
fn compiled_cerror_can_be_caught() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    assert_eq!(
        eval_compiled_zero_arg(
            &mut runtime,
            "(lambda () (handler-case (cerror \"go\" \"bad\") (error () :caught)))",
        ),
        ":CAUGHT",
    );
}

#[test]
fn compiled_handler_bind_rejects_a_handler_that_is_not_a_function() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for bindings in ["((error 5))", "((error #'car) (error 5))"] {
        let lambda =
            format!("(lambda () (handler-case (handler-bind {bindings} 1) (type-error () :te)))");
        assert_eq!(
            eval_compiled_zero_arg(&mut runtime, &lambda),
            ":TE",
            "{bindings}",
        );
    }
}
