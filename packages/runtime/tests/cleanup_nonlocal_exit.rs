//! A handler established by a cleanup form keeps the pending non-local exit.
use ncl_runtime::Runtime;

#[test]
fn handlers_in_cleanup_forms_keep_the_outer_exit() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for (source, expected) in [
        (
            "(list 23 (block b (unwind-protect (return-from b 1) \
               (handler-case (values 1 2) (error () nil)))))",
            "(23 1)",
        ),
        (
            "(list 36 (handler-case (unwind-protect (error \"outer\") (ignore-errors 2)) \
               (error () :caught-outer)))",
            "(36 :CAUGHT-OUTER)",
        ),
        (
            "(list 37 (catch 'k (unwind-protect (throw 'k 1) (handler-case 2 (error () nil)))))",
            "(37 1)",
        ),
    ] {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}
