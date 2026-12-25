//! `make-array` upgrades the element type `nil` to `t`, so the array types that
//! name `nil` hold the arrays it makes.

use ncl_runtime::Runtime;

#[test]
fn array_types_of_nil_elements_follow_the_upgraded_element_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(upgraded-array-element-type nil)", "T"),
        (
            "(typep (make-array 0 :element-type nil) '(vector nil))",
            "T",
        ),
        ("(typep (coerce nil '(vector nil)) '(vector nil))", "T"),
        (
            "(list (multiple-value-list (subtypep '(vector nil) '(vector t)))
                   (multiple-value-list (subtypep '(vector t) '(vector nil)))
                   (multiple-value-list (subtypep '(array nil) '(array (or)))))",
            "((T T) (T T) (T T))",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
