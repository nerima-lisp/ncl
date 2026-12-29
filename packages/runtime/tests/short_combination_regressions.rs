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

#[test]
fn short_combination_accepts_a_macro_operator() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = "(progn
        (defmacro short-collect (&rest values) `(list ,@values))
        (define-method-combination short-collect-combination :operator short-collect)
        (defgeneric short-collect-probe (x) (:method-combination short-collect-combination))
        (defmethod short-collect-probe short-collect-combination ((x integer)) :integer)
        (defmethod short-collect-probe short-collect-combination ((x number)) :number)
        (short-collect-probe 1))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(runtime.format_result(value), "(:INTEGER :NUMBER)");
}
