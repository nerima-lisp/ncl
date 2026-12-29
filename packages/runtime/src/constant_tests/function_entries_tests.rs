use super::*;
use crate::PublishedFunction;

#[test]
fn function_entry_constants_resolve_only_pending_functions() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    let id = FunctionId(u32::MAX);
    let function = Function {
        id: FunctionId(0),
        name: "function-entry-constant".to_owned(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![Constant::FunctionEntry(id)],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };

    let mut pending = BTreeMap::new();
    pending.insert(id.0, PublishedFunction { entry: 0x1234 });
    let pending_table = runtime
        .evaluation()
        .make_constants(
            &function,
            &pending,
            &mut HashMap::new(),
            &mut HashMap::new(),
        )
        .map_err(|error| format!("pending function entry: {error:?}"))?;
    assert_eq!(
        simple_vector_ref(&runtime.context, pending_table, 0)
            .map_err(|error| format!("pending constant lookup: {error:?}"))?
            .bits(),
        0x1234
    );

    let missing = u32::MAX - 1;
    let missing_function = Function {
        constants: vec![Constant::FunctionEntry(FunctionId(missing))],
        ..function
    };
    assert!(matches!(
        runtime.evaluation().make_constants(
            &missing_function,
            &BTreeMap::new(),
            &mut HashMap::new(),
            &mut HashMap::new(),
        ),
        Err(RuntimeError::Native(message)) if message == format!("function entry {missing} is unavailable")
    ));
    Ok(())
}

#[test]
fn a_failed_constant_table_leaves_no_roots() -> Result<(), String> {
    let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
    let function = Function {
        id: FunctionId(0),
        name: "failing-constant-table".to_owned(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: Vec::new(),
        locals: Vec::new(),
        constants: vec![
            Constant::Fixnum(1),
            Constant::FunctionEntry(FunctionId(u32::MAX)),
        ],
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    let mut word = Word::NIL;
    let before = ncl_object::push_root(&mut runtime.context, &mut word);
    assert!(ncl_object::pop_root(&mut runtime.context, before));

    let result = runtime.evaluation().make_constants(
        &function,
        &BTreeMap::new(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    );

    assert!(result.is_err());
    let after = ncl_object::push_root(&mut runtime.context, &mut word);
    assert!(ncl_object::pop_root(&mut runtime.context, after));
    assert_eq!(after, before);
    Ok(())
}
