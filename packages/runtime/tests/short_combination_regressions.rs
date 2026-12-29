//! Regression tests for short method combination definitions.

use ncl_runtime::Runtime;

#[test]
fn standard_combination_definition_keeps_its_namesake_macro() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = "(progn
        (define-method-combination and :identity-with-one-argument t)
        (defgeneric short-and-probe (x) (:method-combination and))
        (defmethod short-and-probe and ((x integer)) :integer)
        (list (and t :macro-ok) (short-and-probe 1)))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(runtime.format_result(value), "(:MACRO-OK :INTEGER)");
}

