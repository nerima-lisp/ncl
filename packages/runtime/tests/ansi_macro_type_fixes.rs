//! Definition macros, symbol accessors, the `#A` reader, and `real` ranges, as
//! the ANSI test suite exercises them.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_forms(gc_stress: bool, cases: &[(&str, &str)]) -> TestResult {
    for (form, expected) in cases {
        let mut runtime = Runtime::new()?;
        runtime.set_gc_stress(gc_stress);
        runtime.set_strict_forwarding(true);
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn variable_definitions_record_their_docstrings() -> TestResult {
    assert_forms(
        true,
        &[
            (
                "(progn (defvar *v* 1 \"first\") \
                   (list *v* (equal (documentation '*v* 'variable) \"first\")))",
                "(1 T)",
            ),
            (
                "(progn (defparameter *p* 2 \"second\") \
                   (list *p* (equal (documentation '*p* 'variable) \"second\")))",
                "(2 T)",
            ),
            (
                "(progn (defconstant +c+ 3 \"third\") \
                   (list +c+ (equal (documentation '+c+ 'variable) \"third\")))",
                "(3 T)",
            ),
            (
                "(let ((x 0)) \
                   (defvar *bound* 200 \"first\") \
                   (defvar *bound* (incf x) \"and ever\") \
                   (list *bound* x (equal (documentation '*bound* 'variable) \"and ever\")))",
                "(200 0 T)",
            ),
        ],
    )
}

#[test]
fn get_takes_a_default_both_as_a_function_and_as_a_place() -> TestResult {
    assert_forms(
        true,
        &[
            ("(get (gensym) :missing 7)", "7"),
            (
                "(let ((s (gensym))) (setf (get s :k) nil) (get s :k 7))",
                "NIL",
            ),
            (
                "(let ((a nil) (b nil) (c nil) (i 0) (s (gensym))) \
                   (list (setf (get (progn (setf a (incf i)) s) \
                                    (progn (setf b (incf i)) :foo) \
                                    (progn (setf c (incf i)) nil)) \
                               t) \
                         a b c i (get s :foo)))",
                "(T 1 2 3 3 T)",
            ),
        ],
    )
}

#[test]
fn symbol_accessors_report_the_offending_datum() -> TestResult {
    assert_forms(
        true,
        &[
            (
                "(handler-case (setf (get 1 :foo) nil) \
                   (type-error (c) (list (type-error-datum c) \
                                         (typep 1 (type-error-expected-type c)))))",
                "(1 NIL)",
            ),
            (
                "(handler-case (setf (symbol-function 1) #'identity) \
                   (type-error (c) (list (type-error-datum c) \
                                         (typep 1 (type-error-expected-type c)))))",
                "(1 NIL)",
            ),
        ],
    )
}

#[test]
fn surplus_destructured_elements_signal_a_program_error() -> TestResult {
    assert_forms(
        true,
        &[(
            "(handler-case (destructuring-bind (foo nil bar) (list 1 2 3) (list foo bar)) \
               (program-error () :program-error))",
            ":PROGRAM-ERROR",
        )],
    )
}

#[test]
fn missing_destructured_elements_signal_a_program_error() -> TestResult {
    assert_forms(
        true,
        &[
            (
                "(handler-case (destructuring-bind (a b) (list 1) (list a b)) \
                   (program-error () :program-error))",
                ":PROGRAM-ERROR",
            ),
            (
                "(progn (defmacro two (a b) (list 'list a b)) \
                   (handler-case (eval '(two 1)) (program-error () :program-error)))",
                ":PROGRAM-ERROR",
            ),
            (
                "(handler-case (eval '(macrolet ((two (a b) (list 'list a b))) (two 1))) \
                   (program-error () :program-error))",
                ":PROGRAM-ERROR",
            ),
        ],
    )
}

#[test]
fn sharp_a_reads_a_vector_up_to_its_fill_pointer() -> TestResult {
    assert_forms(
        true,
        &[(
            "(let ((v '#1a#.(make-array '(10) :fill-pointer 5 :initial-element 17))) \
               (list (length v) (every (lambda (x) (eql x 17)) v)))",
            "(5 T)",
        )],
    )
}

#[test]
fn real_ranges_accept_bignum_and_bignum_ratio_bounds() -> TestResult {
    assert_forms(
        false,
        &[
            (
                "(loop for i = 1 then (ash i 1) for tp = `(real 0 ,i) repeat 80 \
                   unless (and (not (typep -1 tp)) (not (typep -0.0001 tp)) (typep 0 tp) \
                               (typep 0.0001 tp) (typep 1 tp) (typep i tp) \
                               (not (typep (1+ i) tp))) \
                   collect i)",
                "NIL",
            ),
            (
                "(loop for i = 1 then (ash i 1) for tp = `(real ,(- i) 0) repeat 80 \
                   unless (and (not (typep (- -1 i) tp)) (typep (- i) tp) (typep -1 tp) \
                               (typep 0 tp) (not (typep 1 tp)) (not (typep i tp))) \
                   collect i)",
                "NIL",
            ),
            (
                "(loop for i = 4 then (ash i 1) for tp = `(real 0 ,(/ i 3)) repeat 80 \
                   unless (and (not (typep -1 tp)) (typep 0 tp) (typep 0.0001 tp) \
                               (typep (/ i 3) tp) (not (typep (/ (1+ i) 3) tp))) \
                   collect i)",
                "NIL",
            ),
            (
                "(loop for i = 4 then (ash i 1) for tp = `(real ,(- (/ i 3)) 0) repeat 80 \
                   unless (and (not (typep (- -1 (/ i 3)) tp)) (typep (- (/ i 3)) tp) \
                               (typep -1 tp) (typep 0 tp) (not (typep 1 tp))) \
                   collect i)",
                "NIL",
            ),
            // 1d30 is slightly greater than the integer 10^30.
            (
                "(list (typep (expt 10 30) '(real * 1d30)) (typep (expt 10 30) '(real 1d30 *)))",
                "(T NIL)",
            ),
        ],
    )?;
    assert_forms(
        true,
        &[(
            "(let ((b (ash 1 80))) (list (typep 1 `(real 0 ,b)) (typep (1+ b) `(real 0 ,b))))",
            "(T NIL)",
        )],
    )
}

#[test]
fn integer_byte_types_keep_a_rational_complex_part() -> TestResult {
    assert_forms(
        false,
        &[(
            "(loop for i from 1 to 100 \
               always (and (eq (upgraded-complex-part-type `(unsigned-byte ,i)) 'rational) \
                           (eq (upgraded-complex-part-type `(signed-byte ,i)) 'rational)))",
            "T",
        )],
    )
}
