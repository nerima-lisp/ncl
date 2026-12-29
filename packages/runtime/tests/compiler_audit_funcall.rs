//! Function calls use lexical function bindings as specified by CLHS 3.1.2.1.2.3.

use ncl_runtime::Runtime;

#[test]
fn compiled_funcall_name_respects_lexical_binding() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval("(funcall (compile nil '(lambda () (flet ((#1=#:funcall (x) 42)) (#1# (function (lambda () 7)))))))")
        .unwrap_or_else(|error| panic!("compiled flet: {error}"));
    assert_eq!(runtime.format_result(value), "42");
    let value = runtime
        .eval("(funcall (compile nil '(lambda () (funcall (function (lambda () 7))))))")
        .unwrap_or_else(|error| panic!("compiled funcall: {error}"));
    assert_eq!(runtime.format_result(value), "7");
}
