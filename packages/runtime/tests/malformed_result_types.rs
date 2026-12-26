//! Result types that MAP, CONCATENATE, and MERGE reject because a part is malformed.

use ncl_runtime::Runtime;

/// Collect the element type of the vector each operator makes, or the kind of
/// error it signals.
const PROBE: &str = "(defun probe-result-type (type operators)
  (mapcar (lambda (operator)
            (handler-case
                (let ((made (ecase operator
                              (concatenate (concatenate type '(1)))
                              (map (map type #'identity '(1)))
                              (merge (merge type (list 1) (list) #'<))
                              (coerce (coerce '(1) type)))))
                  (if (vectorp made) (array-element-type made) made))
              (type-error () :type-error)
              (error () :error)))
          operators))";

fn check(types: &[&str], operators: &str, expected: &str) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(PROBE)
        .unwrap_or_else(|error| panic!("probe: {error}"));
    runtime
        .eval("(deftype malformed-integer () '(integer \"a\"))")
        .unwrap_or_else(|error| panic!("deftype: {error}"));
    let mut mismatches = Vec::new();
    for result_type in types {
        let form = format!("(probe-result-type '{result_type} '({operators}))");
        let printed = match runtime.eval(&form) {
            Ok(value) => runtime.format_result(value),
            Err(error) => format!("error: {error}"),
        };
        if printed != expected {
            mismatches.push(format!("{result_type}: {printed}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "expected {expected}\n{}",
        mismatches.join("\n")
    );
}

const REJECTED: &str = "(:TYPE-ERROR :TYPE-ERROR :TYPE-ERROR :TYPE-ERROR)";

#[test]
fn a_malformed_integer_element_type_is_a_type_error() {
    check(
        &[
            "(vector (integer \"a\"))",
            "(vector (integer 1.5))",
            "(vector (integer foo))",
            "(vector (integer 0 \"x\"))",
            "(vector (integer 0 (1.5)))",
            "(vector (integer (0 1)))",
            "(vector (integer 0 5 6))",
            "(vector malformed-integer)",
            "(vector (not malformed-integer))",
            "(vector (complex (integer \"a\")))",
            "(vector (or (integer \"a\")))",
            "(vector (and (integer \"a\") fixnum))",
            "(vector (not (integer \"a\")))",
            "(vector (unsigned-byte -1))",
            "(vector (or bit (mod 0)))",
            "(array (integer \"a\") (*))",
            "(simple-array (integer \"a\") 1)",
            "(simple-array (integer \"a\") (1))",
            "(or (vector (integer \"a\")))",
        ],
        "concatenate map merge coerce",
        REJECTED,
    );
}

#[test]
fn a_malformed_constraint_of_an_and_type_is_a_type_error() {
    check(
        &[
            "(and (vector (unsigned-byte -1)) vector)",
            "(and vector (vector (mod 0)))",
            "(and (vector (integer \"a\")) (vector t))",
            "(and vector (or list (vector (integer \"a\"))))",
            "(and vector (integer \"a\"))",
            "(and vector (vector t -1))",
            "(and vector (vector t 1 1))",
            "(and vector (simple-vector foo))",
            "(and vector (array t foo))",
            "(and vector (array t (-1)))",
            "(and vector (array t 1 1))",
            "(and vector (or list vector (vector t -1)))",
            "(and vector (or symbol (vector t -1)))",
            "(and vector (and list string (vector t -1)))",
            "(and vector (not (vector t -1)))",
            "(and vector (vector 5))",
            "(and vector (array t (-1 2)))",
            "(and vector (array t (2 foo)))",
            "(and vector (array t (1 . 2)))",
            "(and vector (vector ((bit) 1)))",
            "(vector (or . 5))",
        ],
        "concatenate map merge coerce",
        REJECTED,
    );
}

#[test]
fn a_malformed_list_type_is_a_type_error() {
    check(
        &[
            "(and list (cons t t t))",
            "(and list (list t))",
            "(cons (integer \"a\") t)",
            "(cons t (vector t -1))",
        ],
        "concatenate map merge",
        "(:TYPE-ERROR :TYPE-ERROR :TYPE-ERROR)",
    );
}

#[test]
fn a_well_formed_type_beyond_the_type_model_makes_a_general_vector() {
    check(
        &[
            "(vector (or (integer 0 18446744073709551616)))",
            "(vector (or symbol (integer 18446744073709551616)))",
            "(vector (not (integer (18446744073709551616) *)))",
            "(vector (or symbol (unsigned-byte *) (unsigned-byte 128) (integer) (integer 5 3)))",
        ],
        "concatenate map merge",
        "(T T T)",
    );
}

#[test]
fn a_constraint_that_leaves_the_representation_open_is_no_error() {
    check(
        &[
            "(and vector (vector t))",
            "(and vector (vector *))",
            "(and vector (or list (array t (2 *))))",
            "(vector (complex *))",
            "(vector (complex (integer 0 18446744073709551616)))",
            "(and vector (simple-array t))",
            "(and simple-array vector)",
            "(and vector (array * *))",
            "(and vector (array t *))",
            "(and vector (or list vector))",
            "(and vector (or list vector symbol))",
            "(and vector (or))",
            "(and vector (satisfies vectorp))",
            "(and vector (not (integer 0 1)))",
            "(and vector (not list))",
            "(array t (*))",
            "(array t 1)",
        ],
        "concatenate map merge",
        "(T T T)",
    );
}

#[test]
fn a_class_object_names_an_element_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let made = runtime
        .eval(
            "(mapcar (lambda (type) (array-element-type (concatenate type '(1))))
                     (let ((integer (find-class 'integer)))
                       (list (list 'vector integer) (list 'and 'vector (list 'vector integer))
                             (list 'vector (find-class 't)))))",
        )
        .unwrap_or_else(|error| panic!("class object: {error}"));
    assert_eq!(runtime.format_result(made), "(SIGNED-BYTE SIGNED-BYTE T)");
}
