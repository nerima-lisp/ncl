//! Standard macros defined in the Lisp prelude.

use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn with_compilation_unit_runs_its_body() {
    assert_results(&[
        ("(with-compilation-unit (:override t) 1 2)", "2"),
        ("(with-compilation-unit (:override t))", "NIL"),
        ("(with-compilation-unit () 3)", "3"),
    ]);
}
