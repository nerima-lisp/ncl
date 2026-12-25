//! `SIGNUM` returns a complex zero unchanged, with the signs of its parts.
use ncl_runtime::Runtime;

#[test]
fn signum_returns_a_complex_zero_unchanged() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let value = runtime
        .eval(
            "(every (lambda (zero) (eql (signum zero) zero))
                    (list #c(0.0 0.0) #c(-0.0 0.0) #c(0.0 -0.0) #c(-0.0 -0.0)))",
        )
        .unwrap_or_else(|error| panic!("signum: {error}"));
    assert_eq!(runtime.format_result(value), "T");
}
