//! Every rounding and remainder function signals `DIVISION-BY-ZERO`.

use ncl_runtime::Runtime;

#[test]
fn a_zero_divisor_signals_division_by_zero() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for operator in [
        "floor",
        "ceiling",
        "truncate",
        "round",
        "ffloor",
        "fceiling",
        "ftruncate",
        "fround",
        "mod",
        "rem",
    ] {
        for (dividend, divisor) in [
            ("3", "0"),
            ("(expt 2 80)", "0"),
            ("1/2", "0"),
            ("3", "0.0d0"),
            ("3.0d0", "0"),
        ] {
            let source = format!(
                "(handler-case (progn ({operator} {dividend} {divisor}) nil) \
                   (division-by-zero () t))"
            );
            let value = runtime
                .eval(&source)
                .unwrap_or_else(|error| panic!("evaluation failed for {source}: {error}"));
            assert_eq!(runtime.format_result(value), "T", "{source}");
        }
    }
}
