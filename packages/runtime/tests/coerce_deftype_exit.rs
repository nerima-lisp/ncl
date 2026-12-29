//! Error propagation from type expanders called by COERCE.

use ncl_runtime::Runtime;

#[test]
fn coerce_propagates_a_deftype_expander_throw() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.eval("(deftype coerce-throw-type () (throw 'coerce-tag 1))")?;
    let result = runtime.eval("(catch 'coerce-tag (coerce 1 'coerce-throw-type) :missed)")?;
    assert_eq!(runtime.format_result(result), "1");
    Ok(())
}

#[test]
fn coerce_rejects_an_invalid_type_specifier() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result =
        runtime.eval("(handler-case (coerce 1 '(integer \"a\")) (type-error () :caught))")?;
    assert_eq!(runtime.format_result(result), ":CAUGHT");
    Ok(())
}
