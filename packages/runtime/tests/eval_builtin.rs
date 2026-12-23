//! Integration tests for EVAL, COMPILE, and reader-control builtins.

use ncl_runtime::Runtime;
use ncl_sys::Word;

#[test]
fn eval_builtin_evaluates_a_form() {
    let mut runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => panic!("runtime initialization failed: {error}"),
    };
    let value = match runtime.eval("(eval '(+ 20 22))") {
        Ok(value) => value,
        Err(error) => panic!("EVAL failed: {error}"),
    };
    assert_eq!(runtime.format_result(value), "42");
}

#[test]
fn compile_builtin_reuses_a_named_function_and_returns_three_values() {
    let mut runtime = new_runtime();
    eval_text(
        &mut runtime,
        "(defun compile-existing-function (x) (+ x 1))",
    );
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal
                (multiple-value-list (compile 'compile-existing-function))
                '(compile-existing-function nil nil))",
        ),
        "T"
    );
    runtime.set_gc_stress(false);
    assert_eq!(
        eval_text(&mut runtime, "(compile-existing-function 41)"),
        "42"
    );
}

#[test]
fn compile_builtin_replaces_a_named_macro_function() {
    let mut runtime = new_runtime();
    eval_text(&mut runtime, "(defmacro compile-existing-macro () 0)");
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal
                (multiple-value-list
                    (compile
                        'compile-existing-macro
                        '(lambda (form environment) 42)))
                '(compile-existing-macro nil nil))",
        ),
        "T"
    );
    runtime.set_gc_stress(false);
    assert_eq!(eval_text(&mut runtime, "(compile-existing-macro)"), "42");
}

#[test]
fn compile_builtin_reuses_a_named_macro_and_returns_name() {
    let mut runtime = new_runtime();
    eval_text(&mut runtime, "(defmacro compile-reused-macro () 0)");
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal
                (multiple-value-list (compile 'compile-reused-macro))
                '(compile-reused-macro nil nil))",
        ),
        "T"
    );
    runtime.set_gc_stress(false);
    assert_eq!(eval_text(&mut runtime, "(compile-reused-macro)"), "0");
}

#[test]
fn compile_builtin_compiles_a_named_lambda() {
    let mut runtime = new_runtime();
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal
                (multiple-value-list
                    (compile 'compile-named-lambda '(lambda (x) (+ x 1))))
                '(compile-named-lambda nil nil))",
        ),
        "T"
    );
    assert_eq!(eval_text(&mut runtime, "(compile-named-lambda 41)"), "42");
}

#[test]

fn compile_builtin_returns_a_function_for_a_nil_name() {
    let mut runtime = new_runtime();
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    assert_eq!(
        eval_text(
            &mut runtime,
            "(let ((values (multiple-value-list (compile nil '(lambda (x) (+ x 2))))))
                (and (= (length values) 3)
                     (null (second values))
                     (null (third values))
                     (= (funcall (first values) 40) 42)))",
        ),
        "T"
    );
}

#[test]
fn compile_builtin_accepts_function_objects_and_rejects_other_objects() {
    let mut runtime = new_runtime();
    assert_eq!(
        eval_text(
            &mut runtime,
            "(let ((values (multiple-value-list (compile nil #'identity))))\n                (and (= (length values) 3)\n                     (eq (first values) #'identity)\n                     (null (second values))\n                     (null (third values))\n                     (= (funcall (first values) 42) 42)))",
        ),
        "T"
    );
    assert!(matches!(
        eval_error(&mut runtime, "(compile nil '#())"),
        ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. } if report.contains(" is not of type ")
    ));
    assert!(matches!(
        eval_error(&mut runtime, "(compile nil 42)"),
        ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. } if report.contains(" is not of type ")
    ));
    assert!(matches!(
        eval_error(&mut runtime, "(compile nil '(lambda (x . y) x))"),
        ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. } if report == "front-end error: ImproperList"
    ));
}

#[test]
fn eval_and_compile_failures_signal_an_error_that_reports_the_reason() {
    for form in [
        "(eval '(function (lambda (x . y) x)))",
        "(compile nil '(lambda (x . y) x))",
    ] {
        let mut runtime = new_runtime();
        assert_eq!(
            eval_text(
                &mut runtime,
                &format!("(handler-case {form} (error (condition) (princ-to-string condition)))"),
            ),
            "\"front-end error: ImproperList\"",
            "{form}"
        );
    }
}

#[test]
fn compile_builtin_installs_a_function_object_under_a_name() {
    let mut runtime = new_runtime();
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal (multiple-value-list (compile 'compile-function-object-probe #'identity))\n                 '(compile-function-object-probe nil nil))",
        ),
        "T"
    );
    assert_eq!(
        eval_text(&mut runtime, "(compile-function-object-probe 42)"),
        "42"
    );
}

#[test]
fn compile_builtin_rejects_a_non_function_name() {
    let mut runtime = new_runtime();
    assert!(matches!(
        eval_error(&mut runtime, "(compile 42 #'identity)"),
        ncl_runtime::RuntimeError::PendingCondition { report: Some(ref report), .. } if report.contains(" is not of type ")
    ));
}

#[test]
fn compile_builtin_compiles_a_named_lambda_definition() {
    let mut runtime = new_runtime();
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal (multiple-value-list (compile 'compile-lambda-probe '(lambda (x) (+ x 2))))\n                 '(compile-lambda-probe nil nil))",
        ),
        "T"
    );
    assert_eq!(eval_text(&mut runtime, "(compile-lambda-probe 40)"), "42");
}

#[test]
fn compile_builtin_returns_nil_values_for_a_nil_name_without_definition() {
    let mut runtime = new_runtime();
    assert_eq!(
        eval_text(
            &mut runtime,
            "(equal (multiple-value-list (compile nil)) '(nil nil nil))",
        ),
        "T"
    );
}

#[test]
fn specialized_array_literals_preserve_values_types_and_identity() {
    let mut runtime = new_runtime();
    let forms = [
        r"(and (equalp #* #()) (eq (array-element-type #*) 'bit))",
        r"(and (equalp #*101 #(1 0 1)) (equal #*101 #*101)
               (eq (array-element-type #*101) 'bit))",
        r"(let ((pair #.(let ((array #*101)) (vector array array))))
              (eq (aref pair 0) (aref pair 1)))",
        r"(let ((array #1=#*101)) (funcall (lambda () (eq array #1#))))",
    ];
    for form in forms {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("evaluation failed for {form}: {error:?}"));
        assert_eq!(runtime.format_result(value), "T", "{form}");
    }

    match runtime.compile("(defun specialized-array-literal-repeated-value () #*101)") {
        Ok(_) => {}
        Err(error) => panic!("literal function compilation failed: {error:?}"),
    }
    assert_eq!(
        eval_text(
            &mut runtime,
            "(eq (specialized-array-literal-repeated-value) (specialized-array-literal-repeated-value))",
        ),
        "T",
    );
}

#[test]
fn general_array_literals_preserve_shape_type_contents_and_identity() {
    let mut runtime = new_runtime();
    let forms = [
        r"(let ((array #.(make-array 2 :element-type 'character :initial-contents '(#\A #\B))))
              (and (equalp array #(#\A #\B))
                   (equal (array-dimensions array) '(2))
                   (eq (array-element-type array) 'character)))",
        r"(let ((array #.(make-array 0 :element-type 'character)))
              (and (equalp array #())
                   (equal (array-dimensions array) '(0))
                   (eq (array-element-type array) 'character)))",
        r"(let ((array #.(make-array 3 :element-type 'bit :initial-contents '(1 0 1))))
              (and (equalp array #*101)
                   (equal (array-dimensions array) '(3))
                   (eq (array-element-type array) 'bit)))",
        r"(let ((array #.(make-array '(2 2) :initial-contents '((1 2) (3 4)))))
              (equal (array-dimensions array) '(2 2)))",
        r"(let ((array #.(make-array '(2 2) :initial-contents '((1 2) (3 4)))))
              (= (aref array 1 0) 3))",
        r"(let ((array #.(make-array '(2 2) :initial-contents '((1 2) (3 4)))))
              (= (aref array 1 1) 4))",
        r"(let ((array #1=#.(make-array 2 :element-type 'character
                                         :initial-contents '(#\A #\B))))
              (funcall (lambda () (eq array #1#))))",
    ];
    for form in forms {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("evaluation failed for {form}: {error:?}"));
        assert_eq!(runtime.format_result(value), "T", "{form}");
    }
}

fn new_runtime() -> Runtime {
    match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => panic!("runtime initialization failed: {error:?}"),
    }
}

fn eval_text(runtime: &mut Runtime, source: &str) -> String {
    match runtime.eval(source) {
        Ok(value) => runtime.format_result(value),
        Err(error) => panic!("evaluation failed: {error:?}"),
    }
}

fn eval_error(runtime: &mut Runtime, source: &str) -> ncl_runtime::RuntimeError {
    match runtime.eval(source) {
        Ok(_) => panic!("expected evaluation to fail"),
        Err(error) => error,
    }
}

#[test]
fn read_eval_evaluates_a_form_through_the_runtime_evaluator() {
    let mut runtime = new_runtime();
    let value = eval_text(&mut runtime, "#.(+ 1 2)");
    assert_eq!(value, "3");
}

#[test]
fn read_eval_nil_disables_sharp_dot_for_the_next_source_form() {
    let mut runtime = new_runtime();
    let error = eval_error(&mut runtime, "(setf *read-eval* nil) #.(+ 1 2)");
    assert!(matches!(
        error,
        ncl_runtime::RuntimeError::Read(ncl_reader::ReadError::ReadEvalDisabled)
    ));
}

#[test]
fn read_eval_observes_changes_between_sharp_dot_dispatches() {
    let mut runtime = new_runtime();
    let error = eval_error(
        &mut runtime,
        "(list #.(progn (setf *read-eval* nil) 1) #.(+ 2 3))",
    );
    assert!(matches!(
        error,
        ncl_runtime::RuntimeError::Read(ncl_reader::ReadError::ReadEvalDisabled)
    ));
    assert_eq!(eval_text(&mut runtime, "*READ-EVAL*"), "NIL");
}

#[test]
fn read_suppress_consumes_sharp_dot_without_evaluation() {
    let mut runtime = new_runtime();
    let value = eval_text(
        &mut runtime,
        "(setf *read-suppress* t) #.(error \"suppressed form was evaluated\")",
    );
    assert_eq!(value, "NIL");
}

#[test]
fn read_eval_result_survives_collections_during_evaluation() {
    let mut runtime = new_runtime();
    runtime.set_gc_stress(true);
    let value = eval_text(
        &mut runtime,
        "'#.(progn (dotimes (i 32) (cons i nil)) '(+ 1 2))",
    );
    assert_eq!(value, "(+ 1 2)");
}

#[test]
fn read_base_rebinding_applies_to_the_next_source_form() {
    let mut runtime = new_runtime();
    let value = eval_text(&mut runtime, "(setf *read-base* 16) 10");
    assert_eq!(value, "16");
}

#[test]
fn read_base_rebinding_applies_after_sharp_dot_within_a_form() {
    let mut runtime = new_runtime();
    let value = eval_text(
        &mut runtime,
        "(let ((*read-base* 10)) '(#.(progn (setf *read-base* 16) 1) A))",
    );
    assert_eq!(value, "(1 10)");
}

#[test]
fn read_suppress_rebinding_applies_after_sharp_dot_within_a_form() {
    let mut runtime = new_runtime();
    eval_text(&mut runtime, "(setf *read-suppress* nil)");
    let value = eval_text(
        &mut runtime,
        "(list '(#.(progn (setf *read-suppress* t) 1) A) *read-suppress*)",
    );
    assert_eq!(value, "NIL");
}

#[test]
fn read_eval_nested_in_dotted_list_survives_gc_stress() {
    let mut runtime = new_runtime();
    runtime.set_gc_stress(true);
    let value = eval_text(
        &mut runtime,
        "'((#.(progn (dotimes (i 32) (cons i nil)) '(+ 1 2)) . T))",
    );
    assert_eq!(value, "(((+ 1 2) . T))");
}

#[test]
fn read_eval_defaults_to_true_and_with_standard_io_syntax_binds_true() {
    let mut runtime = new_runtime();
    let default = eval_text(&mut runtime, "*READ-EVAL*");
    assert_eq!(default, "T");
    let default_float_format = eval_text(&mut runtime, "*READ-DEFAULT-FLOAT-FORMAT*");
    assert_eq!(default_float_format, "SINGLE-FLOAT");

    let value = eval_text(
        &mut runtime,
        "(progn (setf *read-eval* nil) (with-standard-io-syntax *read-eval*))",
    );
    assert_eq!(value, "T");

    let restored = eval_text(&mut runtime, "*READ-EVAL*");
    assert_eq!(restored, "NIL");
}

#[test]
fn with_standard_io_syntax_binds_standard_values_and_restores_outer_values() {
    let mut runtime = new_runtime();
    assert_eq!(eval_text(&mut runtime, "*PRINT-CASE*"), ":UPCASE");
    let source = r#"
        (let ((variables '(*package*
                                           *print-array* *print-base* *print-case* *print-circle*
                                           *print-escape* *print-gensym* *print-length* *print-level*
                                           *print-lines* *print-miser-width* *print-pprint-dispatch*
                                           *print-pretty* *print-radix* *print-readably* *print-right-margin*
                                           *read-base* *read-default-float-format* *read-eval*
                                           *read-suppress* *readtable*
                                           ncl-ext::*print-circle-not-shared*
                                           ncl-ext::*print-vector-length*)))
                          (progv variables
                              '(:outer-package nil 8 :downcase t nil nil 3 2 1 2 :outer-pprint t t nil 10
                                8 double-float nil t :outer-readtable t 4)
                            (and
                              (with-standard-io-syntax
                                (and
                                  (eq (symbol-value '*package*) (find-package "CL-USER"))
                                  (equal (mapcar #'symbol-value
                                                 '(*print-array* *print-base* *print-case* *print-circle*
                                                   *print-escape* *print-gensym* *print-length* *print-level*
                                                   *print-lines* *print-miser-width* *print-pretty* *print-radix*
                                                   *print-readably* *print-right-margin* *read-base*
                                                   *read-default-float-format* *read-eval* *read-suppress*
                                                   ncl-ext::*print-circle-not-shared*
                                                   ncl-ext::*print-vector-length*))
                                         '(t 10 :upcase nil t t nil nil nil nil nil nil t nil 10 single-float
                                           t nil nil nil))
                                  (equal (symbol-value '*print-pprint-dispatch*)
                                         (copy-pprint-dispatch nil))
                                  (and (not (eq (symbol-value '*readtable*) :outer-readtable)) (progn (copy-readtable (symbol-value '*readtable*)) t))))
                              (equal (mapcar #'symbol-value variables)
                                     '(:outer-package nil 8 :downcase t nil nil 3 2 1 2 :outer-pprint t t nil 10
                                       8 double-float nil t :outer-readtable t 4)))))
    "#;
    assert_eq!(eval_text(&mut runtime, source), "T");
}

#[test]
fn eval_builtin_preserves_native_type_error_condition() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    let value = runtime
        .eval("(handler-case (eval '(car 1)) (type-error () t))")
        .unwrap_or_else(|error| panic!("EVAL type-error probe failed: {error}"));
    assert_eq!(runtime.format_result(value), "T");
}

#[test]
fn progv_assert_preserves_lexical_value_after_handler_region() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(
            "(progv '(cl:*compile-file-truename* cl:*load-truename*) (list nil #p\"init.lsp\") (let ((x 1)) (assert t) x))",
        )
        .unwrap_or_else(|error| panic!("form evaluation failed: {error}"));
    assert_eq!(runtime.format_result(value), "1");
}

#[test]
fn eval_preserves_zero_one_and_multiple_values_through_the() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(multiple-value-list (eval '(values)))", "NIL"),
        ("(multiple-value-list (eval '(values 42)))", "(42)"),
        ("(multiple-value-list (eval '(values 1 2 3)))", "(1 2 3)"),
        (
            "(multiple-value-list (eval '(the t (values 1 2))))",
            "(1 2)",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("EVAL failed for {source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn eval_multiple_value_prog1_preserves_all_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(multiple-value-list (eval '(multiple-value-prog1 (values 1 2) nil)))")
        .unwrap_or_else(|error| panic!("EVAL failed: {error}"));
    assert_eq!(runtime.format_result(value), "(1 2)");
}

#[test]
fn eval_multiple_value_prog1_preserves_single_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(multiple-value-list (eval '(multiple-value-prog1 7 nil)))")
        .unwrap_or_else(|error| panic!("EVAL failed: {error}"));
    assert_eq!(runtime.format_result(value), "(7)");
}

#[test]
fn eval_unwind_protect_preserves_all_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(multiple-value-list (eval '(unwind-protect (values 1 2) nil)))")
        .unwrap_or_else(|error| panic!("EVAL failed: {error}"));
    assert_eq!(runtime.format_result(value), "(1 2)");
}

#[test]
fn eval_unwind_protect_preserves_single_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(multiple-value-list (eval '(unwind-protect 7 nil)))")
        .unwrap_or_else(|error| panic!("EVAL failed: {error}"));
    assert_eq!(runtime.format_result(value), "(7)");
}

#[test]
fn eval_value_capture_preserves_zero_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(multiple-value-list (eval '(multiple-value-prog1 (values) nil)))",
        "(multiple-value-list (eval '(unwind-protect (values) nil)))",
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("EVAL failed for {source}: {error}"));
        assert_eq!(runtime.format_result(value), "NIL", "{source}");
    }
}

#[test]
fn eval_multiple_value_call_captures_single_value_arguments() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(multiple-value-list (multiple-value-call #'values 7 8))")
        .unwrap_or_else(|error| panic!("EVAL failed: {error}"));
    assert_eq!(runtime.format_result(value), "(7 8)");
}

#[test]
fn eval_undefined_function_is_caught_by_ignore_errors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(ignore-errors (eval '(ncl-eval-missing-function)))")
        .unwrap_or_else(|error| panic!("IGNORE-ERRORS did not catch EVAL's condition: {error}"));
    assert_eq!(value, Word::NIL);
}

#[test]
fn eval_undefined_function_is_caught_by_handler_case() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(handler-case (eval '(ncl-eval-missing-function)) (undefined-function () 17))")
        .unwrap_or_else(|error| panic!("HANDLER-CASE did not catch EVAL's condition: {error}"));
    assert_eq!(runtime.format_result(value), "17");
}

#[test]
fn direct_undefined_function_is_caught_by_handler_case() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(handler-case (ncl-direct-missing-function) (error () 17))")
        .unwrap_or_else(|error| {
            panic!("HANDLER-CASE did not catch direct undefined function: {error}")
        });
    assert_eq!(runtime.format_result(value), "17");
}

#[test]
fn handled_direct_undefined_function_does_not_leak_condition() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(
            "(handler-case\n             (progn\n               (handler-case (ncl-direct-missing-function) (error () 17))\n               (copy-readtable *readtable* 17))\n             (type-error () 23))",
        )
        .unwrap_or_else(|error| panic!("condition leaked from handled undefined function: {error}"));
    assert_eq!(runtime.format_result(value), "23");
}

#[test]
fn handler_bind_evaluates_a_function_form_once() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(
            "(let ((evaluations 0) \
                   (handled nil)) \
               (handler-bind ((warning (progn \
                                         (setq evaluations (+ evaluations 1)) \
                                         #'(lambda (condition) \
                                             (setq handled t))))) \
                 (signal 'warning)) \
               (list evaluations handled))",
        )
        .unwrap_or_else(|error| {
            panic!("HANDLER-BIND failed to evaluate its handler form: {error}")
        });
    assert_eq!(runtime.format_result(value), "(1 T)");
}

#[test]
fn handler_bind_accepts_an_empty_handler_list() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(handler-bind nil 42)")
        .unwrap_or_else(|error| panic!("HANDLER-BIND with no handlers failed: {error}"));
    assert_eq!(runtime.format_result(value), "42");
}

#[test]
fn defstruct_accessor_is_a_setf_place() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(
            "(defstruct repro (slot nil)) \
             (let ((value (make-repro))) \
               (list (setf (repro-slot value) 42) (repro-slot value)))",
        )
        .unwrap_or_else(|error| panic!("DEFSTRUCT accessor SETF failed: {error}"));
    assert_eq!(runtime.format_result(value), "(42 42)");
}

fn assert_evaluates_to(source: &str, expected: &str) {
    let mut runtime = new_runtime();
    assert_eq!(eval_text(&mut runtime, source), expected, "{source}");
}

#[test]
fn expander_error_under_eval_reaches_an_outer_handler_case() {
    assert_evaluates_to(
        "(progn (defmacro m () (error \"boom\"))
                (handler-case (eval '(m)) (error () :caught)))",
        ":CAUGHT",
    );
}

#[test]
fn expander_throw_under_eval_reaches_an_outer_catch() {
    assert_evaluates_to(
        "(progn (defmacro m () (throw 'k 5))
                (catch 'k (eval '(m))))",
        "5",
    );
}

#[test]
fn forms_after_an_escaping_expansion_do_not_run() {
    assert_evaluates_to(
        "(progn (defvar *ran* nil)
                (defmacro m () (error \"boom\"))
                (list (handler-case (eval '(progn (m) (setq *ran* t))) (error () :caught))
                      *ran*))",
        "(:CAUGHT NIL)",
    );
}

#[test]
fn macrolet_expander_error_reaches_an_outer_handler_case() {
    assert_evaluates_to(
        "(handler-case (eval '(macrolet ((m () (error \"boom\"))) (m))) (error () :caught))",
        ":CAUGHT",
    );
    assert_evaluates_to(
        "(progn (defun fail () (error \"boom\"))
                (handler-case (eval '(macrolet ((m () (funcall (quote fail)))) (m)))
                  (error () :caught)))",
        ":CAUGHT",
    );
}

#[test]
fn expander_error_under_compile_reaches_an_outer_handler_case() {
    assert_evaluates_to(
        "(progn (defmacro m () (error \"boom\"))
                (handler-case (compile nil '(lambda () (m))) (error () :caught)))",
        ":CAUGHT",
    );
}

#[test]
fn deftype_expander_error_reaches_an_outer_handler_case() {
    assert_evaluates_to(
        "(progn (deftype w1-type () (error \"boom\"))
                (handler-case (eval '(let ((x 1)) (declare (type w1-type x)) x))
                  (error () :caught)))",
        ":CAUGHT",
    );
}

#[test]
fn expander_type_error_keeps_the_original_condition() {
    assert_evaluates_to(
        "(progn (defmacro m () (error 'type-error :datum 7 :expected-type 'cons))
                (handler-case (eval '(m)) (type-error (c) (type-error-datum c))))",
        "7",
    );
}

#[test]
fn unhandled_expander_error_under_eval_keeps_its_report() {
    let mut runtime = new_runtime();
    eval_text(&mut runtime, "(defmacro m () (error \"boom\"))");
    let error = format!("{}", eval_error(&mut runtime, "(eval '(m))"));
    assert!(error.contains("boom"), "{error}");
    assert_eq!(eval_text(&mut runtime, "(if t 1 2)"), "1");
}

/// Compile a file holding `contents` with a macro `m` whose expander runs
/// `expander_body`.
fn assert_escapes_compile_file(
    name: &str,
    contents: &str,
    expander_body: &str,
    form: &str,
    expected: &str,
) {
    let path = std::env::temp_dir().join(format!("ncl-{name}-{}.lisp", std::process::id()));
    std::fs::write(&path, contents).unwrap_or_else(|error| panic!("fixture: {error}"));
    let source = form.replace("FILE", &format!("\"{}\"", path.display()));
    let mut runtime = new_runtime();
    eval_text(&mut runtime, &format!("(defmacro m () {expander_body})"));
    assert_eq!(eval_text(&mut runtime, &source), expected, "{source}");
    assert_eq!(eval_text(&mut runtime, "(if t 1 2)"), "1");
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("cleanup: {error}"));
}

#[test]
fn expander_throw_under_compile_file_reaches_an_outer_catch() {
    assert_escapes_compile_file(
        "compile-file-throw",
        "(m)",
        "(throw 'k 5)",
        "(catch 'k (compile-file FILE) :missed)",
        "5",
    );
}

#[test]
fn expander_error_under_compile_file_reaches_an_outer_handler_case() {
    assert_escapes_compile_file(
        "compile-file-error",
        "(m)",
        "(error \"boom\")",
        "(handler-case (compile-file FILE) (file-error () :file) (error () :caught))",
        ":CAUGHT",
    );
}

#[test]
fn compile_time_throw_under_compile_file_reaches_an_outer_catch() {
    assert_escapes_compile_file(
        "compile-file-toplevel",
        "(eval-when (:compile-toplevel) (funcall (lambda () (throw 'k 7))))",
        "nil",
        "(catch 'k (compile-file FILE) :missed)",
        "7",
    );
}

#[test]
fn compile_file_signals_file_error_for_a_missing_source_and_a_blocked_output() {
    let stem = std::env::temp_dir().join(format!("ncl-compile-file-io-{}", std::process::id()));
    let source = stem.with_extension("lisp");
    let output = stem.with_extension("fasl");
    std::fs::write(&source, "1").unwrap_or_else(|error| panic!("fixture: {error}"));
    std::fs::create_dir(&output).unwrap_or_else(|error| panic!("fixture: {error}"));
    let mut runtime = new_runtime();
    for path in [stem.with_extension("absent"), source.clone()] {
        let form = format!(
            "(handler-case (compile-file \"{}\") (file-error () :file-error))",
            path.display()
        );
        assert_eq!(eval_text(&mut runtime, &form), ":FILE-ERROR", "{form}");
    }
    std::fs::remove_dir(&output).unwrap_or_else(|error| panic!("cleanup: {error}"));
    std::fs::remove_file(&source).unwrap_or_else(|error| panic!("cleanup: {error}"));
}

#[test]
fn unhandled_error_in_a_function_called_by_an_expander_keeps_its_report() {
    let mut runtime = new_runtime();
    eval_text(&mut runtime, "(defun fail () (error \"bang\"))");
    let form = "(eval '(macrolet ((m () (funcall (quote fail)))) (m)))";
    let error = format!("{}", eval_error(&mut runtime, form));
    assert!(error.contains("bang"), "{error}");
    assert_eq!(eval_text(&mut runtime, "(if t 1 2)"), "1");
}

/// Each form asks for the expansion of the type `w1-type` at run time.
const DEFTYPE_QUERIES: [&str; 5] = [
    "(typep 1 'w1-type)",
    "(make-array 1 :element-type 'w1-type)",
    "(make-string 1 :element-type 'w1-type)",
    "(subtypep 'w1-type 'integer)",
    "(subtypep 'integer 'w1-type)",
];

#[test]
fn run_time_deftype_expander_error_reaches_an_outer_handler_case() {
    for query in DEFTYPE_QUERIES {
        assert_evaluates_to(
            &format!(
                "(progn (deftype w1-type () (error \"boom\"))
                        (handler-case (eval '{query}) (error () :caught)))"
            ),
            ":CAUGHT",
        );
    }
}

#[test]
fn run_time_deftype_expander_throw_reaches_an_outer_catch() {
    for query in DEFTYPE_QUERIES {
        assert_evaluates_to(
            &format!(
                "(progn (deftype w1-type () (throw 'k 5))
                        (catch 'k (eval '{query}) :missed))"
            ),
            "5",
        );
    }
}

#[test]
fn subtypep_does_not_expand_the_second_type_after_the_first_one_escapes() {
    assert_evaluates_to(
        "(progn (defparameter *ran* nil)
                (deftype w1-first () (throw 'k 5))
                (deftype w1-second () (setq *ran* t) 'integer)
                (list (catch 'k (subtypep 'w1-first 'w1-second)) *ran*))",
        "(5 NIL)",
    );
}

#[test]
fn read_time_throw_under_compile_file_reaches_an_outer_catch_and_restores_bindings() {
    assert_escapes_compile_file(
        "compile-file-read-eval",
        "(in-package :common-lisp) #.(funcall (lambda () (throw :k 5)))",
        "nil",
        "(let ((package *package*)) \
           (list (catch :k (compile-file FILE) :missed) \
                 *compile-file-pathname* \
                 (eq *package* package)))",
        "(5 NIL T)",
    );
}

#[test]
fn a_throw_written_directly_in_eval_reaches_the_outer_catch() {
    let mut runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => panic!("runtime initialization failed: {error}"),
    };
    for (form, expected) in [
        ("(catch 'k (eval '(throw 'k 1)))", "1"),
        ("(catch 'k (eval '(progn (throw 'k 1) 2)))", "1"),
        (
            "(handler-case (eval '(throw 'nosuch 1)) (control-error () 2))",
            "2",
        ),
    ] {
        let value = match runtime.eval(form) {
            Ok(value) => value,
            Err(error) => panic!("{form}: {error}"),
        };
        assert_eq!(runtime.format_result(value), expected, "{form}");
    }
}
