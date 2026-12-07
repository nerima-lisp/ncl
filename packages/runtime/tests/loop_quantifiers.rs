//! Integration tests for LOOP clauses.

use ncl_runtime::Runtime;
use ncl_sys::Word;

#[test]
fn loop_always_and_never_stop_on_their_decisive_values() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval(
            "(and (loop for value in '(1 2 3) always (> value 0))
                  (not (loop for value in '(1 0 3) always (> value 0)))
                  (loop for value in '(1 2 3) never (= value 0))
                  (not (loop for value in '(1 0 3) never (= value 0))))",
        )
        .unwrap_or_else(|error| panic!("LOOP quantifier evaluation failed: {error}"));
    assert_eq!(result, Word::TRUE);
}

#[test]
fn loop_on_applies_the_by_function_to_each_tail() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let result = runtime
        .eval("(loop for tail on (quote (1 2 3 4)) by (function cddr) collect (car tail))")
        .unwrap_or_else(|error| panic!("LOOP ON BY: {error}"));
    assert_eq!(runtime.format_result(result), "(1 3)");
}
