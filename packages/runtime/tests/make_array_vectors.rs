//! Vectors from MAKE-ARRAY work as sequences.

use ncl_runtime::Runtime;

#[test]
fn a_made_vector_has_a_length_inside_a_function() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    runtime
        .eval(
            "(defun cumulate (vec)
               (loop for i from 1 below (length vec)
                     do (incf (aref vec i) (aref vec (1- i))))
               vec)",
        )
        .unwrap_or_else(|error| panic!("DEFUN: {error}"));
    let result = runtime
        .eval(
            "(let ((v (make-array 3)))
               (loop for i from 0 below 3 do (setf (aref v i) (1+ i)))
               (cumulate v))",
        )
        .unwrap_or_else(|error| panic!("LENGTH of a made vector: {error}"));
    assert_eq!(runtime.format_result(result), "#(1 3 6)");
}
