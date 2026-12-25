//! `digit-char` takes any non-negative integer as the weight.

use ncl_runtime::Runtime;

#[test]
fn a_bignum_weight_has_no_digit() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (r"(digit-char 10000000000000000000000)", "NIL"),
        (r"(digit-char 10000000000000000000000 36)", "NIL"),
        (r"(list (digit-char 11 16) (digit-char 10))", "(#\\B NIL)"),
    ] {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    assert!(runtime.eval("(digit-char -1)").is_err());
    assert!(runtime.eval("(digit-char 'a)").is_err());
    assert!(
        runtime
            .eval("(digit-char -10000000000000000000000)")
            .is_err()
    );
}
