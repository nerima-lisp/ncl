//! CLHS 15.1.2.1: `nil` is a subtype of both `bit` and `character`, so it
//! upgrades to itself, and arrays of it are no arrays of `t`.

use ncl_runtime::Runtime;

#[test]
fn array_types_of_nil_elements_follow_the_upgraded_element_type() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        ("(upgraded-array-element-type nil)", "NIL"),
        (
            "(typep (make-array 0 :element-type nil) '(vector nil))",
            "T",
        ),
        ("(typep (coerce nil '(vector nil)) '(vector nil))", "T"),
        (
            "(list (multiple-value-list (subtypep '(vector nil) '(vector t)))
                   (multiple-value-list (subtypep '(vector t) '(vector nil)))
                   (multiple-value-list (subtypep '(array nil) '(array (or)))))",
            "((NIL T) (NIL T) (T T))",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
