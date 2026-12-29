use super::*;

#[test]
fn missing_package_constant_reports_its_name() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    let mut function = constant_alias_function();
    function.constants = vec![Constant::Package("PPN-NOT-REGISTERED".to_owned())];
    let result = runtime.evaluation().make_constants(
        &function,
        &BTreeMap::new(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    );
    assert!(
        matches!(result, Err(RuntimeError::Native(message)) if message.contains("PPN-NOT-REGISTERED"))
    );
    Ok(())
}
