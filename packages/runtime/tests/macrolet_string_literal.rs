//! String literals materialized for local macro expanders.

use ncl_runtime::Runtime;

#[test]
fn macrolet_materializes_quoted_strings() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for source in [
        "(macrolet ((m () \"ab\")) (equal (m) \"ab\"))",
        "(macrolet ((m () '(quote (\"a\" . \"b\")))) (equal (m) '(\"a\" . \"b\")))",
    ] {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), "T");
    }
    Ok(())
}
