//! Long-form DEFINE-METHOD-COMBINATION behavior tests.

use ncl_runtime::Runtime;
use ncl_sys::Word;

#[test]
fn long_form_arguments_follow_each_call_after_effective_method_is_cached() {
    // CLHS 7.6.6.3: :ARGUMENTS binds forms that evaluate to the generic function's arguments.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (stage, form) in [
        ("counter", "(defparameter *ncl-long-form-build-count* 0)"),
        (
            "combination",
            r"(define-method-combination ncl-long-arguments-progn ()
                  ((primary () :required t))
                  (:arguments value)
                  (progn
                    (setq *ncl-long-form-build-count* (1+ *ncl-long-form-build-count*))
                    `(+ ,value (call-method ,(first primary)))))",
        ),
        (
            "generic function",
            "(defgeneric ncl-long-form-arguments-test (value) \
               (:method-combination ncl-long-arguments-progn))",
        ),
        (
            "method",
            "(defmethod ncl-long-form-arguments-test ((value integer)) (* value 2))",
        ),
    ] {
        runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("long-form :ARGUMENTS {stage} failed: {error}"));
    }
    let result = runtime
        .eval(
            "(list (ncl-long-form-arguments-test 17) \
                   (ncl-long-form-arguments-test 29) \
                   *ncl-long-form-build-count*)",
        )
        .unwrap_or_else(|error| panic!("long-form :ARGUMENTS dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(51 87 1)");
}

#[test]
fn long_form_method_cache_tracks_methods_added_after_first_call() {
    // CLHS 7.6.1 and 7.6.2: DEFMETHOD adds a method to the generic function.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-cache-primary ()
                ((primary () :required t))
                `(call-method ,(first primary)))
              (defgeneric ncl-long-cache-test (value)
                (:method-combination ncl-long-cache-primary))
              (defmethod ncl-long-cache-test ((value t)) :general))
            ",
        )
        .unwrap_or_else(|error| panic!("long-form cache setup failed: {error}"));

    let before = runtime
        .eval("(ncl-long-cache-test 1)")
        .unwrap_or_else(|error| panic!("initial long-form dispatch failed: {error}"));
    assert_eq!(runtime.format_result(before), ":GENERAL");

    runtime
        .eval("(defmethod ncl-long-cache-test ((value integer)) :specific)")
        .unwrap_or_else(|error| panic!("adding the specific method failed: {error}"));
    let after = runtime
        .eval("(ncl-long-cache-test 1)")
        .unwrap_or_else(|error| panic!("long-form redispatch failed: {error}"));
    assert_eq!(runtime.format_result(after), ":SPECIFIC");
}

#[test]
fn long_form_cache_refreshes_after_combination_redefinition() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            "(progn
              (define-method-combination ncl-redefined-combination ()
                ((primary ()))
                (declare (ignore primary))
                '':old)
              (defgeneric ncl-redefined-combination-test (value)
                (:method-combination ncl-redefined-combination))
              (defmethod ncl-redefined-combination-test ((value integer)) value))",
        )
        .unwrap_or_else(|error| panic!("cache setup failed: {error}"));
    let before = runtime
        .eval("(ncl-redefined-combination-test 1)")
        .unwrap_or_else(|error| panic!("initial dispatch failed: {error}"));
    assert_eq!(runtime.format_result(before), ":OLD");

    runtime
        .eval(
            "(define-method-combination ncl-redefined-combination ()
               ((primary ()))
               (declare (ignore primary))
               '':new)",
        )
        .unwrap_or_else(|error| panic!("redefining combination failed: {error}"));
    let after = runtime
        .eval("(ncl-redefined-combination-test 1)")
        .unwrap_or_else(|error| panic!("dispatch after redefinition failed: {error}"));
    assert_eq!(runtime.format_result(after), ":NEW");
}

#[test]
fn long_form_cache_refreshes_after_method_redefinition() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-redefined-cache ()
                ((primary () :required t))
                `(call-method ,(first primary)))
              (defgeneric ncl-redefined-cache-test (value)
                (:method-combination ncl-redefined-cache))
              (defmethod ncl-redefined-cache-test ((value integer)) :old))
            ",
        )
        .unwrap_or_else(|error| panic!("cache setup failed: {error}"));
    let old = runtime
        .eval("(ncl-redefined-cache-test 1)")
        .unwrap_or_else(|error| panic!("initial dispatch failed: {error}"));
    assert_eq!(runtime.format_result(old), ":OLD");
    runtime
        .eval("(defmethod ncl-redefined-cache-test ((value integer)) :new)")
        .unwrap_or_else(|error| panic!("redefining method failed: {error}"));
    let new = runtime
        .eval("(ncl-redefined-cache-test 1)")
        .unwrap_or_else(|error| panic!("redispatch failed: {error}"));
    assert_eq!(runtime.format_result(new), ":NEW");
}

#[test]
fn long_form_cache_refreshes_after_adding_a_method() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-cache-add ()
                ((primary () :required t))
                `(list ,@(mapcar (lambda (method) `(call-method ,method)) primary)))
              (defgeneric ncl-long-cache-add-test (value)
                (:method-combination ncl-long-cache-add))
              (defmethod ncl-long-cache-add-test ((value integer)) :integer))
            ",
        )
        .unwrap_or_else(|error| panic!("cache setup failed: {error}"));
    let before = runtime
        .eval("(ncl-long-cache-add-test 1)")
        .unwrap_or_else(|error| panic!("initial dispatch failed: {error}"));
    assert_eq!(runtime.format_result(before), "(:INTEGER)");
    runtime
        .eval("(defmethod ncl-long-cache-add-test ((value number)) :number)")
        .unwrap_or_else(|error| panic!("adding method failed: {error}"));
    let after = runtime
        .eval("(ncl-long-cache-add-test 1)")
        .unwrap_or_else(|error| panic!("redispatch failed: {error}"));
    assert_eq!(runtime.format_result(after), "(:INTEGER :NUMBER)");
}

#[test]
fn long_form_argument_lambda_list_maps_whole_optional_rest_and_key_values() {
    // CLHS 7.6.6.3: :ARGUMENTS binds forms for the generic function's arguments.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-argument-sections ()
                ((primary () :required t))
                (:arguments &whole whole value &optional optional
                            &rest rest &key marker &aux ignored)
                `(list ,whole ,value ,optional ,rest ,marker
                       (call-method ,(first primary))))
              (defgeneric ncl-long-argument-sections-test
                  (value &optional optional &rest rest &key marker)
                (:method-combination ncl-long-argument-sections))
              (defmethod ncl-long-argument-sections-test
                  ((value integer) &optional optional &rest rest &key marker)
                :method))
            ",
        )
        .unwrap_or_else(|error| panic!("long-form argument definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-long-argument-sections-test 5 7 :marker 9)")
        .unwrap_or_else(|error| panic!("long-form argument dispatch failed: {error}"));
    assert_eq!(
        runtime.format_result(result),
        "((5 7 :MARKER 9) 5 7 (:MARKER 9) 9 :METHOD)"
    );
}

#[test]
fn long_form_arguments_bind_defaults_and_supplied_flags() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-argument-defaults ()
                ((primary () :required t))
                (:arguments value &optional (optional 11 optional-p)
                            &key (marker 13 marker-p))
                `(list ,optional ,optional-p ,marker ,marker-p :method))
              (defgeneric ncl-long-argument-defaults-test
                  (value &optional optional &key marker)
                (:method-combination ncl-long-argument-defaults))
              (defmethod ncl-long-argument-defaults-test
                  ((value integer) &optional optional &key marker)
                :method))
            ",
        )
        .unwrap_or_else(|error| panic!("long-form argument definitions failed: {error}"));
    let supplied = runtime
        .eval("(ncl-long-argument-defaults-test 5 7 :marker 9)")
        .unwrap_or_else(|error| panic!("supplied arguments failed: {error}"));
    assert_eq!(runtime.format_result(supplied), "(7 T 9 T :METHOD)");
    let no_key = runtime
        .eval("(ncl-long-argument-defaults-test 5 7)")
        .unwrap_or_else(|error| panic!("omitted key failed: {error}"));
    assert_eq!(runtime.format_result(no_key), "(7 T 13 NIL :METHOD)");
    let omitted = runtime
        .eval("(ncl-long-argument-defaults-test 5)")
        .unwrap_or_else(|error| panic!("omitted arguments failed: {error}"));
    assert_eq!(runtime.format_result(omitted), "(11 NIL 13 NIL :METHOD)");
}

#[test]
fn an_omitted_optional_argument_takes_the_init_form_of_the_arguments_option() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn
               (define-method-combination ncl-long-optional-init () ((methods *))
                 (:arguments x &optional (y :y y-p) (z (list 'list y) z-p))
                 `(list ,x ,y ,y-p ,z ,z-p ,@(mapcar (lambda (m) `(call-method ,m)) methods)))
               (defgeneric ncl-long-optional-init-test (x &optional y z)
                 (:method-combination ncl-long-optional-init))
               (defmethod ncl-long-optional-init-test ((x integer) &optional (y 2) z)
                 (declare (ignore z))
                 y)
               t)",
            "T",
        ),
        (
            "(ncl-long-optional-init-test 0)",
            "(0 :Y NIL (LIST :Y) NIL 2)",
        ),
        (
            "(ncl-long-optional-init-test 0 nil nil)",
            "(0 NIL T NIL T NIL)",
        ),
        ("(ncl-long-optional-init-test 0 1 3)", "(0 1 T 3 T 1)"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn an_optional_init_form_is_evaluated_once_in_each_call_that_omits_the_argument() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn
               (defvar *ncl-init-count* 0)
               (define-method-combination ncl-long-init-value () ((methods *))
                 (:arguments x &optional (y (1+ x)))
                 `(list ,x ,y ,@(mapcar (lambda (m) `(call-method ,m)) methods)))
               (defgeneric ncl-long-init-value-test (x &optional y)
                 (:method-combination ncl-long-init-value))
               (defmethod ncl-long-init-value-test (x &optional y) :m)
               (define-method-combination ncl-long-init-list () ((methods *))
                 (:arguments &whole w x &optional (y '(a b)) (z (length w)))
                 `(list ,x ,y ,z (call-method ,(first methods))))
               (defgeneric ncl-long-init-list-test (x &optional y z)
                 (:method-combination ncl-long-init-list))
               (defmethod ncl-long-init-list-test (x &optional y z) :m)
               (define-method-combination ncl-long-init-count () ((methods *))
                 (:arguments x &optional (y (incf *ncl-init-count*) y-p) (z (list y y-p x)))
                 `(list ,y ,y ,z (call-method ,(first methods))))
               (defgeneric ncl-long-init-count-test (x &optional y z)
                 (:method-combination ncl-long-init-count))
               (defmethod ncl-long-init-count-test (x &optional y z) :m)
               t)",
            "T",
        ),
        ("(ncl-long-init-value-test 1 5)", "(1 5 :M)"),
        ("(ncl-long-init-value-test 1)", "(1 2 :M)"),
        ("(ncl-long-init-value-test 7)", "(7 8 :M)"),
        ("(ncl-long-init-list-test 1)", "(1 (A B) 1 :M)"),
        ("(ncl-long-init-list-test 1 2)", "(1 2 2 :M)"),
        ("(ncl-long-init-count-test 1)", "(1 1 (1 NIL 1) :M)"),
        ("(ncl-long-init-count-test 1 7)", "(7 7 (7 T 1) :M)"),
        ("(ncl-long-init-count-test 1 7 8)", "(7 7 8 :M)"),
        ("(ncl-long-init-count-test 1)", "(2 2 (2 NIL 1) :M)"),
        ("*ncl-init-count*", "2"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}

#[test]
fn long_form_excess_arguments_default_to_nil() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            "(progn
              (define-method-combination ncl-extra-arguments ()
                ((primary () :required t))
                (:arguments value missing &optional extra)
                `(list ,value ,missing ,extra (call-method ,(first primary))))
              (defgeneric ncl-extra-arguments-test (value)
                (:method-combination ncl-extra-arguments))
              (defmethod ncl-extra-arguments-test ((value integer)) :method))",
        )
        .unwrap_or_else(|error| panic!("definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-extra-arguments-test 13)")
        .unwrap_or_else(|error| panic!("dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(13 NIL NIL :METHOD)");
}

#[test]
fn long_form_excess_optional_init_forms_are_evaluated_and_errors_propagate() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r#"
            (progn
              (define-method-combination ncl-extra-optional ()
                ((primary () :required t))
                (:arguments value &optional (extra (+ 1 2)))
                `(list ,extra (call-method ,(first primary))))
              (defgeneric ncl-extra-optional-test (value)
                (:method-combination ncl-extra-optional))
              (defmethod ncl-extra-optional-test ((value integer)) :method)
              (define-method-combination ncl-extra-optional-error ()
                ((primary () :required t))
                (:arguments value &optional (extra (error "init-failed")))
                `(list :body ,extra))
              (defgeneric ncl-extra-optional-error-test (value)
                (:method-combination ncl-extra-optional-error))
              (defmethod ncl-extra-optional-error-test ((value integer)) :method))
            "#,
        )
        .unwrap_or_else(|error| panic!("definitions failed: {error}"));
    let value = runtime
        .eval("(ncl-extra-optional-test 1)")
        .unwrap_or_else(|error| panic!("dispatch failed: {error}"));
    assert_eq!(runtime.format_result(value), "(3 :METHOD)");
    let error = runtime
        .eval("(handler-case (ncl-extra-optional-error-test 1) (error () :caught))")
        .unwrap_or_else(|error| panic!("error handler failed: {error}"));
    assert_eq!(runtime.format_result(error), ":CAUGHT");
}

#[test]
fn long_form_optional_supplied_flag_avoids_user_keyword_collision() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-optional-key-collision ()
                ((primary () :required t))
                (:arguments value &optional (optional nil optional-p)
                            &key ncl-dmc-optional-supplied-p-0)
                `(list ,optional ,optional-p ,ncl-dmc-optional-supplied-p-0
                       (call-method ,(first primary))))
              (defgeneric ncl-optional-key-collision-test
                  (value &optional optional &key ncl-dmc-optional-supplied-p-0)
                (:method-combination ncl-optional-key-collision))
              (defmethod ncl-optional-key-collision-test
                  ((value integer) &optional optional &key ncl-dmc-optional-supplied-p-0)
                :method))
            ",
        )
        .unwrap_or_else(|error| panic!("definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-optional-key-collision-test 1 7 :ncl-dmc-optional-supplied-p-0 :value)")
        .unwrap_or_else(|error| panic!("dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(7 T :VALUE :METHOD)");
}

#[test]
fn long_form_key_supplied_flag_avoids_user_keyword_collision() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            "(progn
              (define-method-combination ncl-key-collision ()
                ((primary () :required t))
                (:arguments value &key (extra nil extra-p) ncl-dmc-supplied-p-0)
                `(list ,extra ,extra-p ,ncl-dmc-supplied-p-0
                       (call-method ,(first primary))))
              (defgeneric ncl-key-collision-test (value &key extra ncl-dmc-supplied-p-0)
                (:method-combination ncl-key-collision))
              (defmethod ncl-key-collision-test
                  ((value integer) &key extra ncl-dmc-supplied-p-0)
                :method))",
        )
        .unwrap_or_else(|error| panic!("definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-key-collision-test 1 :extra 7 :ncl-dmc-supplied-p-0 :value)")
        .unwrap_or_else(|error| panic!("dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(7 T :VALUE :METHOD)");
}

#[test]
fn long_form_arguments_support_explicit_keyword_names_and_other_keys() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-explicit-argument-key ()
                ((primary () :required t))
                (:arguments value &key ((:external local) :fallback local-p)
                            &allow-other-keys)
                `(list ,local ,local-p (call-method ,(first primary))))
              (defgeneric ncl-explicit-argument-key-test
                  (value &key external &allow-other-keys)
                (:method-combination ncl-explicit-argument-key))
              (defmethod ncl-explicit-argument-key-test
                  ((value integer) &key ((:external local)) &allow-other-keys)
                local))
            ",
        )
        .unwrap_or_else(|error| panic!("definitions failed: {error}"));
    let supplied = runtime
        .eval("(ncl-explicit-argument-key-test 1 :external 7 :unlisted 9)")
        .unwrap_or_else(|error| panic!("supplied keyword dispatch failed: {error}"));
    assert_eq!(runtime.format_result(supplied), "(7 T 7)");
    let omitted = runtime
        .eval("(ncl-explicit-argument-key-test 1)")
        .unwrap_or_else(|error| panic!("omitted keyword dispatch failed: {error}"));
    assert_eq!(runtime.format_result(omitted), "(:FALLBACK NIL NIL)");
}

#[test]
fn long_form_rejects_malformed_group_options() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let valid = "(define-method-combination ncl-valid-options () ((primary () :required t :order :most-specific-first)) :valid)";
    runtime
        .eval(valid)
        .unwrap_or_else(|error| panic!("valid method combination definition failed: {error}"));
    for form in [
        "(define-method-combination ncl-bad-required () ((primary () :required t :required nil)) nil)",
        "(define-method-combination ncl-missing-order () ((primary () :order)) nil)",
        "(define-method-combination ncl-late-qualifier () ((primary () :required t :other)) nil)",
    ] {
        assert!(runtime.eval(form).is_err(), "accepted {form}");
    }
}

#[test]
fn long_form_qualifier_groups_honor_order_and_generic_function_binding() {
    // CLHS 7.6.6.3: group patterns classify methods, and :ORDER controls group order.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r#"
            (progn
              (define-method-combination ncl-long-order
                  (&optional (order :most-specific-first))
                ((primary () :order order :required t)
                 (other (:other)))
                (:generic-function generic-function)
                (if (eq generic-function #'ncl-long-order-test)
                    `(list ,@(mapcar (lambda (method)
                                      `(call-method ,method))
                                    primary))
                    `(error "wrong generic function")))
              (defgeneric ncl-long-order-test (value)
                (:method-combination ncl-long-order :most-specific-last))
              (defmethod ncl-long-order-test ((value integer)) :specific)
              (defmethod ncl-long-order-test ((value t)) :general)
              (defmethod ncl-long-order-test :other ((value integer)) :other))
            "#,
        )
        .unwrap_or_else(|error| panic!("long-form group definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-long-order-test 5)")
        .unwrap_or_else(|error| panic!("long-form group dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(:GENERAL :SPECIFIC)");
}

#[test]
fn long_form_required_group_rejects_an_empty_group() {
    // CLHS 7.6.6.3: :REQUIRED signals an error when its method group is empty.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-required ()
                ((primary () :required t)
                 (other (:other)))
                (if primary `(call-method ,(first primary)) :no-primary))
              (defgeneric ncl-long-required-test (value)
                (:method-combination ncl-long-required))
              (defmethod ncl-long-required-test :other ((value t)) :other)
              (define-method-combination ncl-long-optional ()
                ((primary () :required nil)
                 (other (:other)))
                (if primary `(call-method ,(first primary)) :no-primary))
              (defgeneric ncl-long-optional-test (value)
                (:method-combination ncl-long-optional))
              (defmethod ncl-long-optional-test :other ((value t)) :other)
              (and (eq (handler-case
                           (progn (ncl-long-required-test :value) :not-signaled)
                         (error () :caught))
                       :caught)
                   (eq (ncl-long-optional-test :value) :no-primary)))
            ",
        )
        .unwrap_or_else(|error| panic!("long-form required-group check failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn long_form_around_methods_use_make_method_and_call_next_method() {
    // CLHS 7.6.6.3's long-form STANDARD example wraps the primary method with MAKE-METHOD.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-long-around-example ()
                ((around (:around))
                 (primary () :required t))
                (let ((form `(call-method ,(first primary))))
                  (if around
                      `(call-method ,(first around)
                                    ((make-method ,form)))
                      form)))
              (defgeneric ncl-long-around-test (value)
                (:method-combination ncl-long-around-example))
              (defmethod ncl-long-around-test :around ((value integer))
                (+ 100 (call-next-method)))
              (defmethod ncl-long-around-test ((value integer))
                (+ value 1)))
            ",
        )
        .unwrap_or_else(|error| panic!("long-form around definitions failed: {error}"));
    let result = runtime
        .eval("(ncl-long-around-test 17)")
        .unwrap_or_else(|error| panic!("long-form around dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "118");
}

#[test]
fn errors_from_long_form_effective_methods_reach_the_caller() {
    // CLHS 7.6.6.1: the effective method is invoked as the generic function's implementation.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r#"
            (progn
              (defparameter *ncl-long-form-method-ran* nil)
              (define-method-combination ncl-long-error-example ()
                ((primary () :required t))
                `(error "long-form effective method failure"))
              (defgeneric ncl-long-error-test (value)
                (:method-combination ncl-long-error-example))
              (defmethod ncl-long-error-test ((value t))
                (setq *ncl-long-form-method-ran* t))
              (and
                (eq (handler-case
                        (progn (ncl-long-error-test :value) :not-signaled)
                      (error () :caught))
                    :caught)
                (not *ncl-long-form-method-ran*)))
            "#,
        )
        .unwrap_or_else(|error| panic!("long-form error propagation failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn long_form_custom_combination_with_builtin_print_name_uses_symbol_identity() {
    // CLHS 7.6.6: method-combination names are symbols, including package identity.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval("(make-package \"FOO\" :use nil)")
        .unwrap_or_else(|error| panic!("creating FOO failed: {error}"));
    runtime
        .eval("(intern \"AND\" \"FOO\")")
        .unwrap_or_else(|error| panic!("interning FOO::AND failed: {error}"));

    let result = runtime
        .eval(
            r#"
            (progn
              (define-method-combination foo::and ()
                ((primary () :required t))
                `(call-method ,(first primary)))
              (defgeneric foo-and-identity-test (value)
                (:method-combination foo::and))
              (defmethod foo-and-identity-test ((value integer)) :custom-and)
              (unless (not (eq 'foo::and 'cl:and))
                (error "FOO::AND is not distinct from COMMON-LISP:AND"))
              (foo-and-identity-test 1))
            "#,
        )
        .unwrap_or_else(|error| panic!("package-local long-form dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), ":CUSTOM-AND");
}

#[test]
fn unmatched_applicable_method_signals_a_catchable_invalid_method_error() {
    // CLHS 7.6.6.3: unmatched applicable methods use INVALID-METHOD-ERROR.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-unmatched-method-error ()
                ((known (:known)))
                :combination-result)
              (defgeneric ncl-unmatched-method-error-test (value)
                (:method-combination ncl-unmatched-method-error))
              (defmethod ncl-unmatched-method-error-test :unknown ((value t)) :method)
              (eq (handler-case
                      (ncl-unmatched-method-error-test 1)
                    (type-error () :wrong-type)
                    (error () :caught))
                  :caught))
            ",
        )
        .unwrap_or_else(|error| panic!("unmatched-method dispatch failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn unmatched_method_calls_invalid_method_error() {
    // CLHS 7.6.6.3: unmatched applicable methods call INVALID-METHOD-ERROR.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r#"
            (progn
              (defparameter *ncl-invalid-method-error-observed* nil)
              (defun invalid-method-error (method format-control &rest arguments)
                (setq *ncl-invalid-method-error-observed*
                      (list :called
                            (not (null method))
                            (string= format-control
                                     "Applicable method is not accepted by a method group")))
                nil)
              (define-method-combination ncl-invalid-method-context ()
                ((known (:known)))
                :combination-result)
              (defgeneric ncl-invalid-method-context-test (value)
                (:method-combination ncl-invalid-method-context))
              (defmethod ncl-invalid-method-context-test :unknown ((value t)) :method)
              (setq *ncl-invalid-method-error-observed* nil)
              (ncl-invalid-method-context-test :value)
              *ncl-invalid-method-error-observed*)
            "#,
        )
        .unwrap_or_else(|error| panic!("invalid-method combination dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(:CALLED T T)");
}

#[test]
fn no_applicable_method_receives_generic_function_and_original_arguments() {
    // CLHS NO-APPLICABLE-METHOD's default method signals an error.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let default_result = runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-no-applicable-method-progn ()
                ((methods *))
                `(progn))
              (defgeneric ncl-no-applicable-method-test (value marker)
                (:method-combination ncl-no-applicable-method-progn))
              (defmethod ncl-no-applicable-method-test ((value integer) marker) :method)
              (list
                (if (cl::%clos-generic-function-registered-p 'cl:no-applicable-method)
                    :registered
                    :unregistered)
                (handler-case
                    (ncl-no-applicable-method-test :sentinel :second)
                  (error () :default-error))))
            ",
        )
        .unwrap_or_else(|error| panic!("default no-applicable-method dispatch failed: {error}"));
    assert_eq!(
        runtime.format_result(default_result),
        "(:REGISTERED :DEFAULT-ERROR)"
    );

    let result = runtime
        .eval(
            r#"
            (progn
              (defmethod cl:no-applicable-method
                  ((generic-function t) &rest arguments)
                (let ((symbol-status
                        (multiple-value-list
                          (find-symbol "NO-APPLICABLE-METHOD" "COMMON-LISP"))))
                  (list :no-applicable
                        (eq generic-function #'ncl-no-applicable-method-test)
                        arguments
                        (and (eq (first symbol-status) 'cl:no-applicable-method)
                             (eq (second symbol-status) :external)))))
              (ncl-no-applicable-method-test :sentinel :second))
            "#,
        )
        .unwrap_or_else(|error| panic!("user no-applicable-method dispatch failed: {error}"));
    assert_eq!(
        runtime.format_result(result),
        "(:NO-APPLICABLE T (:SENTINEL :SECOND) T)"
    );
}

#[test]
fn standard_dispatch_calls_no_applicable_method_with_generic_function_and_arguments() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (defgeneric ncl-standard-no-applicable-test (value))
              (defmethod ncl-standard-no-applicable-test ((value string)) :method)
              (defmethod cl:no-applicable-method ((generic-function t) &rest arguments)
                (list :no-applicable
                      (eq generic-function #'ncl-standard-no-applicable-test)
                      arguments))
              (ncl-standard-no-applicable-test 1))
            ",
        )
        .unwrap_or_else(|error| panic!("standard no-applicable-method dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(:NO-APPLICABLE T (1))");
}

#[test]
fn long_form_qualifier_predicates_run_in_method_precedence_order() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (defparameter *ncl-qualifier-predicate-order* nil)
              (defun ncl-record-qualifier-predicate-order (qualifiers)
                (push (first qualifiers) *ncl-qualifier-predicate-order*)
                t)
              (define-method-combination ncl-qualifier-predicate-order ()
                ((methods ncl-record-qualifier-predicate-order))
                `(list
                   (reverse *ncl-qualifier-predicate-order*)
                   ,@(mapcar (lambda (method) `(call-method ,method)) methods)))
              (defgeneric ncl-qualifier-predicate-order-test (value)
                (:method-combination ncl-qualifier-predicate-order))
              (defmethod ncl-qualifier-predicate-order-test :specific ((value integer)) :specific)
              (defmethod ncl-qualifier-predicate-order-test :general ((value t)) :general)
              (ncl-qualifier-predicate-order-test 1))
            ",
        )
        .unwrap_or_else(|error| panic!("qualifier predicate dispatch failed: {error}"));
    assert_eq!(
        runtime.format_result(result),
        "((:SPECIFIC :GENERAL) :SPECIFIC :GENERAL)"
    );
}

#[test]
fn long_form_accepts_equal_specializers_with_distinct_qualifiers_in_one_role() {
    // CLHS 7.6.6.1.2 leaves the order of equal-specializer, distinct-qualifier
    // methods to the combination body; a single role admits both.
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-same-role-order-sensitive ()
                ((methods *))
                `(list ,@(mapcar (lambda (method) `(call-method ,method)) methods)))
              (defgeneric ncl-same-role-order-sensitive-test (value)
                (:method-combination ncl-same-role-order-sensitive))
              (defmethod ncl-same-role-order-sensitive-test :left ((value integer)) :left)
              (defmethod ncl-same-role-order-sensitive-test :right ((value integer)) :right)
              (ncl-same-role-order-sensitive-test 1))
            ",
        )
        .unwrap_or_else(|error| panic!("ambiguous method order dispatch failed: {error}"));
    let result = runtime.format_result(result);
    assert!(
        result == "(:LEFT :RIGHT)" || result == "(:RIGHT :LEFT)",
        "single role should return both method results, got {result}"
    );
}

#[test]
fn long_form_accepts_equal_specializers_in_distinct_roles() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            r"
            (progn
              (define-method-combination ncl-distinct-method-roles ()
                ((left (:left))
                 (right (:right)))
                `(list
                   ,@(mapcar (lambda (method) `(call-method ,method)) left)
                   ,@(mapcar (lambda (method) `(call-method ,method)) right)))
              (defgeneric ncl-distinct-method-roles-test (value)
                (:method-combination ncl-distinct-method-roles))
              (defmethod ncl-distinct-method-roles-test :left ((value integer)) :left)
              (defmethod ncl-distinct-method-roles-test :right ((value integer)) :right)
              (ncl-distinct-method-roles-test 1))
            ",
        )
        .unwrap_or_else(|error| panic!("distinct method roles dispatch failed: {error}"));
    assert_eq!(runtime.format_result(result), "(:LEFT :RIGHT)");
}

#[test]
fn long_form_dispatch_distinguishes_eql_specializers() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime.eval("(progn
      (define-method-combination ncl-eql-combination () ((primary () :required t)) `(call-method ,(first primary)))
      (defgeneric ncl-eql-dispatch (value) (:method-combination ncl-eql-combination))
      (defmethod ncl-eql-dispatch ((value t)) :general)
      (defmethod ncl-eql-dispatch ((value (eql 42))) :specific)
      (list (ncl-eql-dispatch 42) (ncl-eql-dispatch 41)))")
      .unwrap_or_else(|error| panic!("EQL dispatch: {error}"));
    assert_eq!(runtime.format_result(result), "(:SPECIFIC :GENERAL)");
}
