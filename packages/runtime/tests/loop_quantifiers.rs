//! Integration tests for LOOP quantifiers.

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
