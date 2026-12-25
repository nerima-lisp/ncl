//! Evaluator tests for the initial values of standard variables.

use ncl_runtime::Runtime;

#[test]
fn listener_and_signal_variables_start_as_nil() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for name in [
        "*",
        "**",
        "***",
        "+",
        "++",
        "+++",
        "-",
        "/",
        "//",
        "///",
        "*break-on-signals*",
    ] {
        let source =
            format!("(list (boundp '{name}) {name} (let (({name} 1)) (symbol-value '{name})))");
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), "(T NIL 1)", "{source}");
    }
}
