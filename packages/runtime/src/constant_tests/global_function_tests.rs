use super::*;

#[test]
fn function_constant_survives_collection_inside_list() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|e| format!("runtime: {e:?}"))?;
    runtime.context.set_gc_stress(true);
    runtime.context.set_strict_forwarding(true);
    let mut function = constant_alias_function();
    function.constants = vec![
        Constant::Symbol {
            package: "COMMON-LISP".into(),
            name: "CAR".into(),
        },
        Constant::Structure {
            kind: StructureKind::GlobalFunction,
            elements: vec![ConstantIndex(0)],
        },
        Constant::Nil,
        Constant::Structure {
            kind: StructureKind::List,
            elements: vec![ConstantIndex(1), ConstantIndex(2)],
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
    let symbol =
        simple_vector_ref(&runtime.context, table, 0).map_err(|e| format!("symbol: {e:?}"))?;
    let list = simple_vector_ref(&runtime.context, table, 3).map_err(|e| format!("list: {e:?}"))?;
    let actual = ncl_object::car(&runtime.context, list).map_err(|e| format!("car: {e:?}"))?;
    let expected = ncl_object::symbol_function(&runtime.context, symbol)
        .map_err(|e| format!("function: {e:?}"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn function_constant_rejects_bad_arity_and_unbound_cells() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|e| format!("runtime: {e:?}"))?;
    for (constants, expected) in [
        (
            vec![Constant::Structure {
                kind: StructureKind::GlobalFunction,
                elements: vec![],
            }],
            ncl_object::ObjectError::Layout,
        ),
        (
            vec![
                Constant::Fixnum(42),
                Constant::Structure {
                    kind: StructureKind::GlobalFunction,
                    elements: vec![ConstantIndex(0)],
                },
            ],
            ncl_object::ObjectError::TypeError,
        ),
        (
            vec![
                Constant::Symbol {
                    package: "COMMON-LISP-USER".into(),
                    name: "UNBOUND-LITERAL-FUNCTION".into(),
                },
                Constant::Structure {
                    kind: StructureKind::GlobalFunction,
                    elements: vec![ConstantIndex(0)],
                },
            ],
            ncl_object::ObjectError::Unbound,
        ),
    ] {
        let mut function = constant_alias_function();
        function.constants = constants;
        let result = runtime.evaluation().make_constants(
            &function,
            &BTreeMap::new(),
            &mut HashMap::new(),
            &mut HashMap::new(),
        );
        assert!(matches!(result, Err(RuntimeError::Object(actual)) if actual == expected));
    }
    Ok(())
}
