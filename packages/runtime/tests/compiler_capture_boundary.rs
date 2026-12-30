//! Compiled closures retain values across the capture load offset boundary.

use ncl_runtime::Runtime;

#[test]
fn compiled_closure_reads_all_captures_at_load_offset_boundary() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for count in [27, 28] {
        let names = (0..count)
            .map(|index| format!("v{index}"))
            .collect::<Vec<_>>()
            .join(" ");
        let values = (0..count)
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let source = format!(
            "(funcall (funcall (compile nil '(lambda ({names}) (lambda () (list {names})))) {values}))"
        );
        let result = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{count} captures: {error}"));
        assert_eq!(runtime.format_result(result), format!("({values})"));
    }
}
