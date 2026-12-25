//! End-to-end tests for condition slots, designators and handler types.

use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
    Ok(())
}

#[test]
fn slots_are_inherited_and_identified_by_name() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn \
               (define-condition base () ((a :initarg :a :initform 'x :reader base-a))) \
               (define-condition left (base) ((b :initarg :b :initform 'y :reader left-b))) \
               (define-condition right () ((c :initarg :c :initarg :cc :reader right-c))) \
               (define-condition both (left right) () (:default-initargs :a 'z)) \
               (let ((x (make-condition 'both :cc 1 :c 2))) \
                 (list (base-a x) (left-b x) (right-c x))))",
            "(Z Y 1)",
        ),
        (
            "(progn \
               (define-condition bad-datum (type-error) ((extra :initarg :extra :reader extra))) \
               (let ((x (make-condition 'bad-datum :datum 1 :expected-type 'symbol :extra 2))) \
                 (list (type-error-datum x) (type-error-expected-type x) (extra x))))",
            "(1 SYMBOL 2)",
        ),
        (
            "(progn \
               (define-condition my-unbound (unbound-slot) ()) \
               (let ((x (make-condition 'my-unbound :name 's :instance 7))) \
                 (list (cell-error-name x) (unbound-slot-instance x))))",
            "(S 7)",
        ),
    ])
}

#[test]
fn condition_designators_accept_classes_and_format_functions()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(typep (make-condition (find-class 'simple-error)) 'simple-error)",
            "T",
        ),
        (
            "(handler-case (error (formatter \"x\")) (simple-error () :simple))",
            ":SIMPLE",
        ),
        (
            "(handler-case (error 7) (type-error (c) (type-error-datum c)))",
            "7",
        ),
        (
            "(handler-case (warn 'error) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "(handler-case (warn (make-condition 'warning) 1) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "(not (string= (with-output-to-string (*error-output*) (warn \"w\")) \"\"))",
            "T",
        ),
    ])
}

#[test]
fn handlers_take_type_specifiers_class_objects_and_symbol_functions()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(handler-case (error \"e\") ((or type-error simple-error) () :or))",
            ":OR",
        ),
        (
            "(handler-case (handler-case (error \"e\") (nil () :none)) (error () :outer))",
            ":OUTER",
        ),
        (
            "(block b (handler-bind ((#.(find-class 'error) (lambda (c) (return-from b :class)))) \
               (error \"e\")))",
            ":CLASS",
        ),
        (
            "(progn (defun throwing-handler (c) (declare (ignore c)) (throw 'done :symbol)) \
               (catch 'done (handler-bind ((error 'throwing-handler)) (error \"e\"))))",
            ":SYMBOL",
        ),
    ])
}

#[test]
fn classes_may_share_a_reader_over_differently_named_slots()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = ncl_runtime::Runtime::new()?;
    let value = runtime.eval(
        "(progn (define-condition first-shared (error) ((a :initarg :a :reader shared))) \
                (define-condition second-shared (error) ((b :initarg :b :reader shared))) \
                (list (shared (make-condition 'first-shared :a 1)) \
                      (shared (make-condition 'second-shared :b 2))))",
    )?;
    assert_eq!(runtime.format_result(value), "(1 2)");
    Ok(())
}

fn assert_condition_form(source: &str, expected: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = ncl_runtime::Runtime::new()?;
    let value = runtime.eval(source)?;
    assert_eq!(runtime.format_result(value), expected, "{source}");
    Ok(())
}

#[test]
fn handler_specifiers_expand_deftype_names() -> Result<(), Box<dyn std::error::Error>> {
    assert_condition_form(
        "(progn (deftype my-error () 'simple-error) \
                (defun any-condition (c) (declare (ignore c)) t) \
                (deftype any-type () '(satisfies any-condition)) \
                (list (handler-case (error \"x\") (my-error () :alias)) \
                      (handler-case (error \"x\") (any-type () :satisfies)) \
                      (handler-case (error \"x\") ((or warning my-error) () :or)) \
                      (handler-case (error \"x\") \
                        ((and error (not any-type)) () :no) (error () :fell-through))))",
        "(:ALIAS :SATISFIES :OR :FELL-THROUGH)",
    )
}

#[test]
fn a_signalling_type_test_does_not_see_its_own_handler() -> Result<(), Box<dyn std::error::Error>> {
    assert_condition_form(
        "(progn (defun failing-test (c) (declare (ignore c)) (error \"inside the test\")) \
                (handler-case (handler-case (error \"x\") ((satisfies failing-test) () :no)) \
                  (error () :outer)))",
        ":OUTER",
    )
}

#[test]
fn a_shared_reader_reads_the_slot_of_the_instance_class() -> Result<(), Box<dyn std::error::Error>>
{
    assert_condition_form(
        "(progn (define-condition c1 (error) \
                  ((message :initarg :message :reader err-message) (text :initarg :text))) \
                (define-condition c2 (error) ((text :initarg :text :reader err-message))) \
                (define-condition c3 (c1) ()) \
                (list (err-message (make-condition 'c1 :message 1 :text 2)) \
                      (err-message (make-condition 'c2 :text 3)) \
                      (err-message (make-condition 'c3 :message 4 :text 5))))",
        "(1 3 4)",
    )
}

#[test]
fn standard_readers_find_their_slot_in_multiply_inherited_classes()
-> Result<(), Box<dyn std::error::Error>> {
    assert_condition_form(
        "(progn (define-condition my-file-error (file-error simple-error) ()) \
                (define-condition my-stream-error (stream-error simple-error) ()) \
                (define-condition my-package-error (package-error simple-error) ()) \
                (define-condition my-unreadable (print-not-readable simple-error) ()) \
                (list (file-error-pathname \
                        (make-condition 'my-file-error :format-control \"c\" :pathname :p)) \
                      (stream-error-stream \
                        (make-condition 'my-stream-error :format-control \"c\" :stream :s)) \
                      (package-error-package \
                        (make-condition 'my-package-error :format-control \"c\" :package :k)) \
                      (print-not-readable-object \
                        (make-condition 'my-unreadable :format-control \"c\" :object :o))))",
        "(:P :S :K :O)",
    )
}

#[test]
fn handler_specifiers_call_satisfies_predicates_and_reject_unknown_names()
-> Result<(), Box<dyn std::error::Error>> {
    assert_condition_form(
        "(progn (defun any-condition (c) (declare (ignore c)) t) \
                (defun no-condition (c) (declare (ignore c)) nil) \
                (list (handler-case (error \"x\") ((satisfies any-condition) () :satisfies)) \
                      (handler-case (error \"x\") ((and error (satisfies any-condition)) () :and)) \
                      (handler-case (error \"x\") \
                        ((and error (not (satisfies no-condition))) () :not)) \
                      (handler-case (error \"x\") \
                        ((or (satisfies no-condition) warning) () :no) (error () :fell-through)) \
                      (handler-case (handler-bind ((no-such-type #'identity)) :body) \
                        (type-error (c) (type-error-datum c))) \
                      (handler-case (handler-bind (((or error no-such-type) #'identity)) :body) \
                        (type-error () :rejected))))",
        "(:SATISFIES :AND :NOT :FELL-THROUGH NO-SUCH-TYPE :REJECTED)",
    )
}

#[test]
fn default_initargs_and_initforms_yield_to_supplied_values_and_propagate_exits()
-> Result<(), Box<dyn std::error::Error>> {
    assert_condition_form(
        "(progn (define-condition c4 (error) \
                  ((a :initarg :a :initform (error \"initform\") :reader c4-a) \
                   (b :initarg :b :reader c4-b)) \
                  (:default-initargs :b (error \"default\"))) \
                (define-condition c5 (error) ((x :initarg :x :reader c5-x))) \
                (list (c4-a (make-condition 'c4 :a 1 :b 2)) \
                      (handler-case (make-condition 'c4 :a 1) (simple-error () :default)) \
                      (handler-case (make-condition 'c4 :b 2) (simple-error () :initform)) \
                      (handler-case (c5-x (make-condition 'error)) (error () :reader))))",
        "(1 :DEFAULT :INITFORM :READER)",
    )
}

#[test]
fn a_default_initarg_that_is_not_a_function_is_an_error() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    let outcome = runtime.eval(
        "(progn (ncl-ext::define-condition-class 'fixnum-default '(error) '() nil \
                  (list (cons :k 1))) \
           (handler-case (make-condition 'fixnum-default) (error () :error)))",
    );
    if let Ok(value) = outcome {
        assert_eq!(runtime.format_result(value), ":ERROR");
    }
    Ok(())
}

#[test]
fn a_redeclared_slot_keeps_its_initarg_and_takes_the_new_initform()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(progn (define-condition general (error) ((x :initarg :x :reader general-x))) \
           (define-condition special (general) ((x :initform 7))) \
           (list (general-x (make-condition 'special)) \
                 (general-x (make-condition 'special :x 2))))",
    )?;
    assert_eq!(runtime.format_result(value), "(7 2)");
    Ok(())
}

#[test]
fn a_reader_is_a_method_on_a_shared_generic_function() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(progn \
               (defclass part () ((name :initarg :name :accessor part-name))) \
               (define-condition missing-part (error) ((name :initarg :name :reader part-name))) \
               (list (part-name (make-instance 'part :name 1)) \
                     (part-name (make-condition 'missing-part :name 2))))",
            "(1 2)",
        ),
        (
            "(progn \
               (define-condition lost-item (error) ((name :initarg :name :reader item-name))) \
               (defclass item () ((name :initarg :name :accessor item-name))) \
               (list (item-name (make-condition 'lost-item :name 1)) \
                     (item-name (make-instance 'item :name 2))))",
            "(1 2)",
        ),
        (
            "(progn \
               (define-condition open-reader (error) ((x :initarg :x :reader open-x))) \
               (defmethod open-x ((value integer)) (- value)) \
               (list (open-x (make-condition 'open-reader :x 1)) (open-x 5)))",
            "(1 -5)",
        ),
        (
            "(progn \
               (define-condition outer (error) ((a :initarg :a :reader nearest))) \
               (define-condition inner (outer) ((b :initarg :b :reader nearest))) \
               (list (nearest (make-condition 'inner :a 1 :b 2)) \
                     (nearest (make-condition 'outer :a 1))))",
            "(2 1)",
        ),
        (
            "(progn \
               (define-condition told (error) () (:report \"told\")) \
               (let ((x (make-condition (find-class 'told)))) \
                 (list (typep x 'told) (string= (princ-to-string x) \"told\"))))",
            "(T T)",
        ),
    ])
}

#[test]
fn redefining_a_parent_keeps_its_subclasses_and_instances() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(progn \
               (define-condition ancestor (error) ((x :initarg :x :reader ancestor-x))) \
               (define-condition heir (ancestor) ()) \
               (defparameter *old* (make-condition 'heir :x 1)) \
               (define-condition ancestor (error) ((x :initarg :x :reader ancestor-x))) \
               (list (ancestor-x *old*) \
                     (ancestor-x (make-condition 'heir :x 2)) \
                     (typep *old* 'ancestor)))",
            "(1 2 T)",
        ),
        (
            "(progn \
               (define-condition upper (error) ()) \
               (define-condition lower (upper) ()) \
               (define-condition upper (lower) ()) \
               (typep (make-condition 'upper) 'lower))",
            "T",
        ),
    ])
}

#[test]
fn redefining_the_slots_never_reads_another_slot_of_an_old_instance()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[(
        "(progn \
           (define-condition shifting (error) \
             ((a :initarg :a :reader shifting-a) (b :initarg :b :reader shifting-b))) \
           (defparameter *kept* (make-condition 'shifting :a 1 :b 2)) \
           (define-condition shifting (error) \
             ((b :initarg :b :reader shifting-b) (a :initarg :a :reader shifting-a))) \
           (list (handler-case (shifting-a *kept*) (error () :refused)) \
                 (shifting-a (make-condition 'shifting :a 3 :b 4))))",
        "(:REFUSED 3)",
    )])
}

#[test]
fn a_report_function_prints_a_condition_without_escaping() -> Result<(), Box<dyn std::error::Error>>
{
    assert_forms(&[
        (
            "(progn (define-condition reported (error) ((x :initarg :x :reader reported-x)) \
                      (:report (lambda (c s) (format s \"x is ~A\" (reported-x c))))) \
                    t)",
            "T",
        ),
        (
            "(format nil \"~A\" (make-condition 'reported :x 3))",
            "\"x is 3\"",
        ),
        (
            "(princ-to-string (make-condition 'reported :x 4))",
            "\"x is 4\"",
        ),
        (
            "(subseq (prin1-to-string (make-condition 'reported :x 3)) 0 2)",
            "\"#<\"",
        ),
        (
            "(progn (define-condition delegated (error) ((run :initarg :run :reader delegated-run)) \
                      (:report (lambda (c s) (funcall (delegated-run c) s)))) \
                    t)",
            "T",
        ),
        (
            "(let ((*print-escape* t)) \
               (list (princ-to-string \
                       (make-condition 'delegated :run #'(lambda (s) (write \"text\" :stream s)))) \
                     *print-escape*))",
            "(\"text\" T)",
        ),
        (
            "(format nil \"~A ~A\" \
               (make-condition 'delegated \
                 :run #'(lambda (s) (make-list 5000) (gc) (write-string \"moved\" s))) \
               'next)",
            "\"moved NEXT\"",
        ),
        (
            "(let ((*print-escape* t)) \
               (list (block done \
                       (princ-to-string \
                         (make-condition 'delegated \
                           :run #'(lambda (s) (declare (ignore s)) (return-from done :left))))) \
                     *print-escape*))",
            "(:LEFT T)",
        ),
        (
            "(handler-case \
                 (princ-to-string \
                   (make-condition 'delegated \
                     :run #'(lambda (s) (declare (ignore s)) (error \"no report\")))) \
               (error () :failed))",
            ":FAILED",
        ),
    ])
}

#[test]
fn a_function_as_format_control_writes_the_report() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(string= (with-output-to-string (*error-output*) (warn (formatter \"mind ~A\") 1)) \
                      (format nil \"WARNING: mind 1~%\"))",
            "T",
        ),
        (
            "(handler-case (error (formatter \"bad ~A\") 1) (error (c) (princ-to-string c)))",
            "\"bad 1\"",
        ),
        (
            "(princ-to-string (make-condition 'simple-error :format-control (formatter \"x\")))",
            "\"x\"",
        ),
        (
            "(format nil \"~A ~A\" \
               (make-condition 'simple-error \
                 :format-control #'(lambda (s a b) \
                                     (make-list 5000) (gc) (write-string a s) (princ b s)) \
                 :format-arguments (list (copy-seq \"moved\") 2)) \
               'next)",
            "\"moved2 NEXT\"",
        ),
        (
            "(subseq (prin1-to-string (make-condition 'simple-error \
                                        :format-control (formatter \"x\"))) \
                     0 2)",
            "\"#<\"",
        ),
        (
            "(progn (define-condition worded (simple-error) () (:report \"own\")) \
                    (princ-to-string (make-condition 'worded :format-control (formatter \"x\"))))",
            "\"own\"",
        ),
    ])
}

#[test]
fn improper_format_arguments_are_refused() -> Result<(), Box<dyn std::error::Error>> {
    for arguments in [
        "'(1 . 2)",
        "7",
        "(let ((tail (list 1))) (setf (cdr tail) tail) tail)",
    ] {
        assert_condition_form(
            &format!(
                "(let ((c (make-condition 'simple-error \
                            :format-control #'(lambda (s &rest r) (princ (length r) s)) \
                            :format-arguments {arguments}))) \
                   (handler-case (princ-to-string c) (error () :refused)))"
            ),
            ":REFUSED",
        )?;
    }
    Ok(())
}

/// The error output of a process whose evaluation of `form` fails.
fn failure_output(form: &str) -> Result<String, Box<dyn std::error::Error>> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", form])
        .output()?;
    assert!(!output.status.success(), "{form}");
    Ok(String::from_utf8(output.stderr)?)
}

#[test]
fn an_unhandled_condition_with_added_slots_keeps_its_standard_report()
-> Result<(), Box<dyn std::error::Error>> {
    let stderr = failure_output(
        "(progn (define-condition extended (type-error) ((extra :initarg :extra))) \
                (error 'extended :extra 2 :datum 1 :expected-type 'symbol))",
    )?;
    let report = "native error: The value 1 is not of type SYMBOL.";
    assert!(stderr.contains(report), "{stderr}");
    Ok(())
}

#[test]
fn an_unhandled_condition_reports_through_its_function() -> Result<(), Box<dyn std::error::Error>> {
    for signaling in [
        "error 'reported",
        "cerror \"go on\" 'reported",
        "error (formatter \"own ~A\") \"text\"",
        "cerror \"go on\" (formatter \"own ~A\") \"text\"",
    ] {
        let stderr = failure_output(&format!(
            "(progn (define-condition reported (error) () \
                      (:report (lambda (c s) (declare (ignore c)) (write-string \"own text\" s)))) \
                    ({signaling}))"
        ))?;
        assert!(stderr.contains("native error: own text"), "{stderr}");
    }
    let mut runtime = Runtime::new()?;
    runtime.eval("(defvar *reports* 0)")?;
    runtime.eval(
        "(define-condition recurring (error) () \
           (:report (lambda (c s) (declare (ignore s)) (incf *reports*) (error c))))",
    )?;
    assert!(runtime.eval("(error 'recurring)").is_err());
    let bounded = runtime.eval("(<= 1 *reports* 2)")?;
    assert_eq!(runtime.format_result(bounded), "T");
    assert_forms(&[
        (
            "(progn (define-condition cautioned (warning) () \
                      (:report (lambda (c s) (declare (ignore c)) (write-string \"own text\" s)))) \
                    (let ((text (with-output-to-string (*error-output*) (warn 'cautioned)))) \
                      (if (search \"own text\" text) t nil)))",
            "T",
        ),
        (
            "(progn (define-condition leaving (error) ((leave :initarg :leave :reader leave)) \
                      (:report (lambda (c s) (declare (ignore s)) (funcall (leave c))))) \
                    (block done (error 'leaving :leave #'(lambda () (return-from done :left)))))",
            ":LEFT",
        ),
    ])
}
