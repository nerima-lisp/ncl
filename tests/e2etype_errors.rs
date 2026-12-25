//! End-to-end tests for the datum and expected type of `TYPE-ERROR`s signalled
//! by Rust builtins.

use ncl_runtime::Runtime;

fn assert_type_errors(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (form, expected) in cases {
        let source = format!(
            "(handler-case {form} \
               (type-error (c) (list (type-error-datum c) (type-error-expected-type c))))"
        );
        let value = runtime.eval(&source)?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn numeric_builtins_name_the_offending_argument() -> Result<(), Box<dyn std::error::Error>> {
    assert_type_errors(&[
        ("(mod 'a 2)", "(A REAL)"),
        ("(rem 2 \"b\")", "(\"b\" REAL)"),
        ("(floor 1 'b)", "(B REAL)"),
        ("(truncate 'a)", "(A REAL)"),
        ("(ash 'a 1)", "(A INTEGER)"),
        ("(ash 1 2.5d0)", "(2.5 INTEGER)"),
        ("(logand 1 'a)", "(A INTEGER)"),
        ("(logior 1/2)", "(1/2 INTEGER)"),
        ("(gcd 4 'a)", "(A INTEGER)"),
        ("(lcm 'a)", "(A INTEGER)"),
    ])
}

#[test]
fn array_builtins_name_the_non_array_or_the_subscript() -> Result<(), Box<dyn std::error::Error>> {
    assert_type_errors(&[
        ("(aref 5 0)", "(5 ARRAY)"),
        ("(array-rank 'a)", "(A ARRAY)"),
        ("(array-dimensions 5)", "(5 ARRAY)"),
        ("(aref (vector 1 2) 2)", "(2 (INTEGER 0 (2)))"),
        ("(setf (aref (vector 1 2) 5) 0)", "(5 (INTEGER 0 (2)))"),
        ("(row-major-aref (vector 1 2) 9)", "(9 (INTEGER 0 (2)))"),
        ("(array-dimension (vector 1) 3)", "(3 (INTEGER 0 (1)))"),
        ("(svref 5 0)", "(5 SIMPLE-VECTOR)"),
        ("(svref (vector 1) 4)", "(4 (INTEGER 0 (1)))"),
    ])
}

#[test]
fn structure_accessors_and_copiers_name_a_non_structure() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(progn (defstruct point x) \
                (list (handler-case (point-x 5) \
                        (type-error (c) \
                          (list (type-error-datum c) \
                                (class-name (type-error-expected-type c))))) \
                      (handler-case (copy-point 'a) \
                        (type-error (c) \
                          (list (type-error-datum c) (type-error-expected-type c)))) \
                      (handler-case (setf (point-x 7) 1) \
                        (type-error (c) \
                          (list (type-error-datum c) \
                                (class-name (type-error-expected-type c)))))))",
    )?;
    assert_eq!(
        runtime.format_result(value),
        "((5 POINT) (A STRUCTURE-OBJECT) (7 POINT))"
    );
    Ok(())
}

#[test]
fn structure_and_condition_accessors_name_the_wrong_argument()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(progn (defstruct probe a) \
           (mapcar (lambda (thunk) (handler-case (funcall thunk) (type-error () :type-error))) \
             (list (lambda () (probe-a 1)) \
                   (lambda () (setf (probe-a 1) 2)) \
                   (lambda () (copy-probe 1)) \
                   (lambda () (cell-error-name 1)) \
                   (lambda () (unbound-slot-instance 1)) \
                   (lambda () (stream-error-stream 1)) \
                   (lambda () (file-error-pathname 1)) \
                   (lambda () (package-error-package 1)))))",
    )?;
    assert_eq!(
        runtime.format_result(value),
        "(:TYPE-ERROR :TYPE-ERROR :TYPE-ERROR :TYPE-ERROR :TYPE-ERROR :TYPE-ERROR :TYPE-ERROR \
         :TYPE-ERROR)"
    );
    Ok(())
}

#[test]
fn array_operators_signal_errors_for_wrong_arguments() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(mapcar (lambda (thunk) (handler-case (funcall thunk) (error () :error))) \
           (list (lambda () (row-major-aref 1 0)) \
                 (lambda () (array-total-size 1)) \
                 (lambda () (array-dimensions 1)) \
                 (lambda () (array-in-bounds-p 1 0)) \
                 (lambda () (array-row-major-index 1)) \
                 (lambda () (array-rank 1)) \
                 (lambda () (array-dimension 1 0)) \
                 (lambda () (array-dimension \"ab\" :x)) \
                 (lambda () (setf (aref 1 0) 2)) \
                 (lambda () (setf (sbit 1 0) 1))))",
    )?;
    assert_eq!(
        runtime.format_result(value),
        "(:ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR :ERROR)"
    );
    Ok(())
}
