//! Integration tests for the Common Lisp PARSE-INTEGER function.

use ncl_runtime::Runtime;

#[test]
fn parse_integer_signals_parse_error_on_junk() {
    let mut runtime =
        Runtime::new().unwrap_or_else(|error| panic!("runtime initialization failed: {error}"));
    let value = runtime
        .eval("(handler-case (parse-integer \"12a\") (parse-error () :seen))")
        .unwrap_or_else(|error| panic!("PARSE-INTEGER evaluation failed: {error:?}"));
    assert_eq!(runtime.format_result(value), ":SEEN");
}
