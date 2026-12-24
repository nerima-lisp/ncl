//! Non-simple arrays seen through `STRINGP`, `ADJUST-ARRAY` and `VECTOR-PUSH-EXTEND`.

use ncl_arrays::{
    AdjustOptions, ArrayElementType, ArrayOptions, adjust_array, array_dimensions, make_array,
    vector_push_extend,
};
use ncl_object::{HeapRootedWord, ObjectError, StorageCondition, ThreadContext, Word};
use ncl_runtime::Runtime;

fn assert_forms(forms: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let mut failures = Vec::new();
    for &(source, expected) in forms {
        let actual = match runtime.eval(source) {
            Ok(value) => runtime.format_result(value),
            Err(error) => error.to_string(),
        };
        if actual != expected {
            failures.push(format!("{source}: got {actual}, want {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

fn assert_errors(forms: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let sources = forms
        .iter()
        .map(|form| format!("(handler-case {form} (error () :bad))"))
        .collect::<Vec<_>>();
    let forms = sources
        .iter()
        .map(|source| (source.as_str(), ":BAD"))
        .collect::<Vec<_>>();
    assert_forms(&forms)
}

#[test]
fn non_simple_character_vectors_are_strings() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(stringp (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))",
            "T",
        ),
        (
            "(stringp (make-array 3 :element-type 'character :adjustable t))",
            "T",
        ),
        (
            "(let ((s (make-array 2 :element-type 'character :displaced-to \"abc\" \
              :displaced-index-offset 1))) (list (stringp s) (string= s \"bc\") (char s 1)))",
            "(T T #\\c)",
        ),
        (
            "(let ((s (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))) \
              (list (string= s \"ab\") (char s 2) (eq (string s) s) (simple-string-p s)))",
            "(T #\\c T NIL)",
        ),
        (
            "(let ((s (make-array 3 :element-type 'character :fill-pointer 2 \
              :initial-contents \"abc\"))) (nstring-upcase s) (setf (char s 2) #\\z) \
              (list (string= s \"AB\") (char s 2)))",
            "(T #\\z)",
        ),
    ])
}

#[test]
fn adjust_array_follows_clhs() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(adjust-array (make-array '(4) :initial-element 0) '(6) :initial-element 17)",
            "#(0 0 0 0 17 17)",
        ),
        (
            "(let ((a (make-array 3 :adjustable t))) (eq a (adjust-array a 5)))",
            "T",
        ),
        (
            "(let ((a (make-array '(2 2) :adjustable t :initial-contents '((1 2) (3 4))))) \
              (adjust-array a '(3 3) :initial-element 0) \
              (list (aref a 0 1) (aref a 1 0) (aref a 1 1) (aref a 2 2)))",
            "(2 3 4 0)",
        ),
        (
            "(handler-case (make-array 3 :displaced-index-offset 1) (type-error () :error))",
            ":ERROR",
        ),
        (
            "(handler-case (adjust-array (make-array 3) 3 :displaced-index-offset 1) \
              (type-error () :error))",
            ":ERROR",
        ),
        (
            "(handler-case (adjust-array (make-array 2) 2 :initial-element 0 \
              :initial-contents '(1 2)) (type-error () :error))",
            ":ERROR",
        ),
        (
            "(adjust-array (make-array 1 :initial-element 0) 2 :initial-element 1 \
              :initial-element 2 :allow-other-keys t :unknown 3)",
            "#(0 1)",
        ),
        (
            "(adjust-array (make-array 1 :initial-element 0) 1 :allow-other-keys nil)",
            "#(0)",
        ),
        (
            "(adjust-array (make-array 2) 2 :initial-contents '(1 2))",
            "#(1 2)",
        ),
        (
            "(let ((v (adjust-array (make-array 2 :element-type 'bit) 3))) \
              (list (typep v 'bit-vector) (length v) (aref v 2)))",
            "(T 3 0)",
        ),
        (
            "(let ((s (adjust-array \"ab\" 3 :initial-element #\\c))) (string= s \"abc\"))",
            "T",
        ),
        (
            "(let* ((a (make-array 4 :initial-element nil)) \
                    (v (make-array 2 :displaced-to a :displaced-index-offset 2 \
                                     :adjustable t :fill-pointer 2))) \
              (vector-push-extend 'foo v 7) (fill-pointer v))",
            "3",
        ),
        (
            "(let ((v (make-array 1 :adjustable t :fill-pointer 0))) \
              (dotimes (i 5) (vector-push-extend i v)) \
              (list (fill-pointer v) (aref v 4)))",
            "(5 4)",
        ),
    ])
}

#[test]
fn coerce_converts_the_missing_types() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(coerce #* 'list)", "NIL"),
        ("(coerce #*10 'list)", "(1 0)"),
        (
            "(let ((v (coerce '(1 0) 'bit-vector))) \
              (list (typep v 'bit-vector) (aref v 0) (aref v 1)))",
            "(T 1 0)",
        ),
        ("(coerce '(1 2) '(vector (unsigned-byte 8)))", "#(1 2)"),
        (
            "(handler-case (coerce '(-1) '(vector (unsigned-byte 8))) (type-error () :bad))",
            ":BAD",
        ),
        (
            "(handler-case (coerce 1.5 '(complex rational)) (type-error () :bad))",
            ":BAD",
        ),
        ("(coerce '|A| 'character)", "#\\A"),
        ("(coerce 0 'complex)", "0"),
        ("(coerce 5/3 'complex)", "5/3"),
        ("(complexp (coerce 1.0 'complex))", "T"),
        ("(coerce 1 (class-of 1))", "1"),
        ("(coerce '(1 0) (find-class 'vector))", "#(1 0)"),
        ("(funcall (coerce '(lambda () 10) 'function))", "10"),
        ("(let ((x *readtable*)) (eq (coerce x (type-of x)) x))", "T"),
        (
            "(handler-case (coerce #(1 2 3) '(vector * 4)) (type-error () :mismatch))",
            ":MISMATCH",
        ),
    ])
}

#[test]
fn adjust_array_rejects_malformed_options() -> Result<(), Box<dyn std::error::Error>> {
    assert_errors(&[
        "(adjust-array (make-array 1) 'x)",
        "(adjust-array (make-array 1) 3 5 6)",
        "(adjust-array (make-array 1) 2 :element-type 'no-such-type)",
        "(adjust-array (make-array 1) 2 :element-type 'bit)",
        "(adjust-array (make-array 1 :fill-pointer 1) 2 :fill-pointer 'x)",
        "(adjust-array (make-array 1) 1 :displaced-to (make-array 3) :displaced-index-offset 'x)",
        "(adjust-array (make-array 1) 1 :displaced-to (make-array 3) :displaced-index-offset -1)",
        "(adjust-array (make-array 1) 2 :initial-contents '(1 2 3))",
        "(adjust-array \"ab\" 3 :initial-element 1)",
        "(adjust-array \"ab\" 2 :initial-contents '(1 2))",
        "(adjust-array (make-array 1 :element-type 'bit :adjustable t) 2 :initial-element 5)",
    ])
}

#[test]
fn adjust_array_accepts_neutral_options() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(length (adjust-array (make-array 1 :element-type 'bit) 2 :element-type 'bit))",
            "2",
        ),
        (
            "(adjust-array (make-array 1 :initial-element 0) 2 :displaced-to nil \
              :initial-element 5)",
            "#(0 5)",
        ),
        (
            "(let ((v (make-array 4 :fill-pointer 2 :initial-element 0))) \
              (list (fill-pointer (adjust-array v 5 :fill-pointer nil)) \
                    (fill-pointer (adjust-array v 5 :fill-pointer t))))",
            "(2 5)",
        ),
    ])
}

type Growth = fn(&mut ThreadContext, &ncl_object::Runtime, Word) -> Result<Word, ObjectError>;

#[test]
fn a_failed_allocation_leaves_the_array_alone() -> Result<(), ObjectError> {
    let adjust: Growth =
        |ctx, runtime, array| adjust_array(ctx, runtime, array, &[4], AdjustOptions::default());
    let extend: Growth = |ctx, runtime, array| {
        vector_push_extend(ctx, runtime, array, Word::NIL, 1).map(|(_, array)| array)
    };
    let runtime = ncl_object::Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    for (grow, adjustable, fill_pointer) in [
        (adjust, false, None),
        (adjust, true, Some(2)),
        (extend, true, Some(2)),
    ] {
        let options = ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(1),
            adjustable,
            fill_pointer,
            displaced_to: None,
            displaced_index_offset: 0,
        };
        let array = make_array(&mut ctx, &runtime, &[2], options)?;
        let array = HeapRootedWord::new(&ctx, array)?;
        let mut failures = 0;
        loop {
            ctx.thread_access()
                .set_fail_allocation_after_for_test(failures)?;
            let result = grow(&mut ctx, &runtime, array.get());
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            if result.is_ok() {
                break;
            }
            assert_eq!(
                result,
                Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
            );
            assert_eq!(array_dimensions(&ctx, array.get()), Ok(vec![2]));
            failures += 1;
            assert!(failures < 16, "the array never grew");
        }
        assert!(failures > 0, "nothing was allocated");
    }
    Ok(())
}

#[test]
fn string_functions_check_non_simple_arguments() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(string= (string-trim (make-array 1 :element-type 'character :fill-pointer 1 \
              :initial-contents \"x\") \"xax\") \"a\")",
            "T",
        ),
        (
            "(stringp (make-array '(1 1) :element-type 'character))",
            "NIL",
        ),
    ])?;
    assert_errors(&[
        "(string-trim #*1 \"xax\")",
        "(string-trim (make-array '(1 1) :element-type 'character) \"xax\")",
        "(setf (char (vector 1) 0) #\\a)",
        "(setf (char (make-array 1 :element-type 'character :adjustable t) 5) #\\a)",
    ])
}

#[test]
fn coerce_rejects_objects_outside_the_type() -> Result<(), Box<dyn std::error::Error>> {
    assert_errors(&[
        "(coerce 1 '(integer x))",
        "(coerce 1 '(satisfies evenp))",
        "(coerce 1 '(or symbol cons))",
        "(coerce 3 '(integer 10 20))",
        "(coerce #(1 2) '(array t (2 2)))",
        "(coerce '(1 2 3) '(array t 2))",
        "(coerce 1 'symbol)",
        "(coerce (make-array '(1 1)) 'list)",
        "(coerce 3 'list)",
        "(coerce '(1 . 2) 'vector)",
        "(coerce '(1) 'string)",
        "(coerce '(2) 'bit-vector)",
        "(coerce '(a) '(vector fixnum))",
        "(coerce '(1) '(vector double-float))",
        "(coerce nil 'character)",
        "(coerce \"ab\" 'character)",
        "(coerce 5 'character)",
        "(coerce '(foo) 'function)",
        "(coerce 3 'function)",
        "(coerce '((a) b) 'function)",
        "(coerce 'no-such-function-xyz 'function)",
        "(coerce #c(1.0 2.0) '(complex rational))",
        "(coerce 'a 'complex)",
        "(coerce 'a 'float)",
    ])
}

#[test]
fn coerce_reaches_each_target_representation() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(eq (coerce 'car '(function (t) t)) #'car)", "T"),
        ("(eq (coerce 'car 'function) #'car)", "T"),
        (
            "(let ((f (lambda () 1))) (eq f (coerce f 'compiled-function)))",
            "T",
        ),
        ("(coerce '(1 2) '(array t 1))", "#(1 2)"),
        (
            "(string= (coerce '(#\\a) '(array character (1))) \"a\")",
            "T",
        ),
        ("(coerce '(1) '(simple-array * (*)))", "#(1)"),
        ("(length (coerce nil 'vector))", "0"),
        ("(coerce '(1 2) '(vector fixnum))", "#(1 2)"),
        ("(coerce '(1 2) '(vector integer))", "#(1 2)"),
        (
            "(= (aref (coerce '(1.5) '(vector double-float)) 0) 1.5)",
            "T",
        ),
        ("(coerce \"a\" 'character)", "#\\a"),
        (
            "(let ((z (coerce 1 '(complex double-float)))) \
              (list (= (realpart z) 1.0) (= (imagpart z) 0.0)))",
            "(T T)",
        ),
        ("(complexp (coerce 1 '(complex (float 0.0 9.0))))", "T"),
        ("(coerce 1 '(complex (integer 0 5)))", "1"),
        ("(coerce 1 '(complex (rational 0 5)))", "1"),
        ("(coerce 1 '(complex real))", "1"),
        (
            "(let ((z (coerce #c(1 2) '(complex double-float)))) \
              (list (= (realpart z) 1.0) (= (imagpart z) 2.0)))",
            "(T T)",
        ),
        ("(= (coerce -3 'float) -3.0)", "T"),
        (
            "(= (/ (coerce (expt 2 64) 'float) (coerce (expt 2 63) 'float)) 2.0)",
            "T",
        ),
        ("(< (coerce (- (expt 2 64)) 'float) 0)", "T"),
    ])
}

#[test]
fn type_specifiers_tell_simple_arrays_and_wide_bytes_apart()
-> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        ("(typep (make-array '(2 3)) 'simple-array)", "T"),
        ("(typep (make-array nil) '(simple-array * nil))", "T"),
        (
            "(typep (make-array '(2 3) :adjustable t) 'simple-array)",
            "NIL",
        ),
        (
            "(typep (make-array 3 :fill-pointer 1) 'simple-array)",
            "NIL",
        ),
        (
            "(typep (make-array 1 :displaced-to (vector 1 2)) 'simple-array)",
            "NIL",
        ),
        ("(typep #0a1 '(array * nil))", "T"),
        ("(typep #2a((1)) '(array * nil))", "NIL"),
        (
            "(list (typep #1a(1 2) 'simple-vector) (svref #1a(1 2) 1))",
            "(T 2)",
        ),
        (
            "(multiple-value-list (subtypep '(unsigned-byte 64) 'integer))",
            "(T T)",
        ),
        (
            "(list (typep 18446744073709551615 '(unsigned-byte 64)) \
              (typep 18446744073709551616 '(unsigned-byte 64)))",
            "(T NIL)",
        ),
    ])
}
