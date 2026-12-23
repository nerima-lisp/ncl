//! Integration tests for LAMBDA-LIST-KEYWORDS.
use ncl_runtime::Runtime;

#[test]
fn lambda_list_keywords_is_a_constant_list() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        (
            "lambda-list-keywords",
            "(&ALLOW-OTHER-KEYS &AUX &BODY &ENVIRONMENT &KEY &OPTIONAL &REST &WHOLE)",
        ),
        ("(constantp 'lambda-list-keywords)", "T"),
    ] {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}
