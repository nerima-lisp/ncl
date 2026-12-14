//! DEFINE-CONDITION report designators are function names or lambda expressions.
use ncl_runtime::Runtime;

#[test]
fn report_designators_are_evaluated_as_functions() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for source in [
        "(defun cmp3-reporter (condition stream) (declare (ignore condition stream)))",
        "(define-condition cmp3-named (condition) () (:report cmp3-reporter))",
        "(define-condition cmp3-lambda (condition) () (:report (lambda (c s) (declare (ignore c s)))))",
        "(define-condition cmp3-string (condition) () (:report \"text\"))",
        "(flet ((cmp3-local (c s) (declare (ignore c s)))) (define-condition cmp3-lexical (condition) () (:report cmp3-local)))",
    ] {
        runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
}
