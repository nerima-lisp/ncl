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
                .evaluation()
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

#[test]
fn literal_object_rejects_an_unresolved_reference() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    let mut function = constant_alias_function();
    function.constants = vec![Constant::LiteralObject {
        identity: 7,
        value: ConstantIndex(0),
    }];
    let mut literals = HashMap::new();
    let result = runtime.evaluation().make_constants(
        &function,
        &BTreeMap::new(),
        &mut HashMap::new(),
        &mut literals,
    );
    assert!(matches!(
        result,
        Err(RuntimeError::Object(ncl_object::ObjectError::Layout))
    ));
    assert!(literals.is_empty());
    Ok(())
}

#[test]
fn pathname_constant_rejects_extra_and_unresolved_elements() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    for constants in [
        vec![Constant::Structure {
            kind: StructureKind::Pathname,
            elements: vec![ConstantIndex(0)],
        }],
        vec![
            Constant::StringBytes(b"a".to_vec()),
            Constant::Structure {
                kind: StructureKind::Pathname,
                elements: vec![ConstantIndex(0), ConstantIndex(0)],
            },
        ],
    ] {
        let mut function = constant_alias_function();
        function.constants = constants;
        let result = runtime.evaluation().make_constants(
            &function,
            &BTreeMap::new(),
            &mut HashMap::new(),
            &mut HashMap::new(),
        );
        assert!(matches!(
            result,
            Err(RuntimeError::Object(ncl_object::ObjectError::Layout))
        ));
    }
    Ok(())
}
