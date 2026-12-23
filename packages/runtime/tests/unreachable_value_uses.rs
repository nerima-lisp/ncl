//! Unreachable code that uses a value the optimizer merges must still compile.

use ncl_runtime::Runtime;

#[test]
fn unreachable_self_loop_may_use_a_merged_value() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));

    runtime
        .eval(
            "(defun f ()
               (let* ((x 1) (a (the fixnum x)) (b (the fixnum x)))
                 (tagbody (go end) spin (print b) (go spin) end)
                 (list a b)))",
        )
        .unwrap_or_else(|error| panic!("definition failed: {error}"));
    let value = runtime
        .eval("(f)")
        .unwrap_or_else(|error| panic!("call failed: {error}"));

    assert_eq!(runtime.format_result(value), "(1 1)");
}
