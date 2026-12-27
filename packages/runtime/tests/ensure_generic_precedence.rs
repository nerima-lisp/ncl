//! Integration tests for explicit generic-function argument precedence.

use ncl_runtime::Runtime;

#[test]
fn explicit_precedence_orders_methods_and_rejects_an_incomplete_order() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let form = "(progn \
      (ensure-generic-function 'ncl-order-test :lambda-list '(a b) \
                               :argument-precedence-order '(b a)) \
      (defmethod ncl-order-test ((a integer) (b t)) :first) \
      (defmethod ncl-order-test ((a t) (b integer)) :second) \
      (ncl-order-test 1 2))";
    let value = runtime
        .eval(form)
        .unwrap_or_else(|error| panic!("{form}: {error}"));
    assert_eq!(runtime.format_result(value), ":SECOND");
    let invalid = "(handler-case \
      (progn (ensure-generic-function 'ncl-invalid-order :lambda-list '(a b) \
                                      :argument-precedence-order '(a)) nil) \
      (program-error () t))";
    let value = runtime
        .eval(invalid)
        .unwrap_or_else(|error| panic!("{invalid}: {error}"));
    assert_eq!(runtime.format_result(value), "T");
}
