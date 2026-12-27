use super::*;

#[test]
fn a_list_constant_keeps_its_elements_and_last_cdr_across_collections() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|e| format!("runtime: {e:?}"))?;
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let mut function = constant_alias_function();
    function.constants = vec![
        Constant::StringBytes(b"first".to_vec()),
        Constant::StringBytes(b"second".to_vec()),
        Constant::StringBytes(b"last cdr".to_vec()),
        Constant::Structure {
            kind: StructureKind::List,
            elements: [0, 1, 0, 2].map(ConstantIndex).to_vec(),
        },
    ];
    let table = runtime
        .evaluation()
        .make_constants(
            &function,
            &BTreeMap::new(),
            &mut HashMap::new(),
            &mut HashMap::new(),
        )
        .map_err(|e| format!("constants: {e:?}"))?;
    let entry = |index| {
        simple_vector_ref(&runtime.context, table, index)
            .map_err(|e| format!("constant {index}: {e:?}"))
    };
    let mut cursor = entry(3)?;
    for index in [0, 1, 0] {
        let element =
            ncl_object::car(&runtime.context, cursor).map_err(|e| format!("car: {e:?}"))?;
        assert_eq!(element, entry(index)?);
        cursor = ncl_object::cdr(&runtime.context, cursor).map_err(|e| format!("cdr: {e:?}"))?;
    }
    assert_eq!(cursor, entry(2)?);
    Ok(())
}
