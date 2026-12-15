use super::*;

#[test]
fn pathname_constant_rejects_missing_and_non_string_namestrings() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    for constants in [
        vec![Constant::Structure {
            kind: StructureKind::Pathname,
            elements: Vec::new(),
        }],
        vec![
            Constant::Fixnum(1),
            Constant::Structure {
                kind: StructureKind::Pathname,
                elements: vec![ConstantIndex(0)],
            },
        ],
    ] {
        let mut function = constant_alias_function();
        function.constants = constants;
        assert!(
            runtime
                .make_constants(
                    &function,
                    &BTreeMap::new(),
                    &mut HashMap::new(),
                    &mut HashMap::new()
                )
                .is_err()
        );
    }
    Ok(())
}
