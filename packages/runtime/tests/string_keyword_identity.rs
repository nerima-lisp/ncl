//! Common Lisp string keyword arguments use symbol identity.

use ncl_runtime::Runtime;

#[test]
fn string_keywords_require_keyword_identity() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            r#"(handler-case (string-upcase "abc" '#:start 1) (program-error () :caught))"#,
            ":CAUGHT",
        ),
        (r#"(string-upcase "abc" :start 1)"#, r#""aBC""#),
        (
            r#"(handler-case (string-upcase "abc" 7 1) (program-error () :caught))"#,
            ":CAUGHT",
        ),
        (
            r#"(handler-case (string-upcase "abc" :start) (program-error () :caught))"#,
            ":CAUGHT",
        ),
        (
            r#"(string-upcase "abc" '#:start 1 :allow-other-keys t)"#,
            r#""ABC""#,
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
