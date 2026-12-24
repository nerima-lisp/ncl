//! Array element types that denote subtypes of `character` or `bit`.

use ncl_runtime::Runtime;

#[test]
fn subtypes_of_character_and_bit_upgrade_to_them() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            r"(upgraded-array-element-type '(member #\0 #\1))",
            "CHARACTER",
        ),
        (r"(upgraded-array-element-type '(eql #\a))", "CHARACTER"),
        (r"(upgraded-array-element-type '(member 0 1))", "BIT"),
        (r"(upgraded-array-element-type '(member #\0 1))", "T"),
        (
            r"(let ((s (make-array 2 :element-type '(member #\0 #\1) :initial-contents '(#\1 #\1)))) (list (stringp s) (typep s '(vector (member #\0 #\1))) (multiple-value-list (parse-integer s))))",
            "(T T (11 2))",
        ),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
}
