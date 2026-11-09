use super::*;

#[test]
fn unreferenced_bindings_still_need_valid_symbol_ids() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(9)?;
    let foreign = SymbolId::try_from_index(CompilationUnitId::new(1), 0)?;
    let _ = fixture.bindings.bind_variable(fixture.root, foreign)?;
    let function = fixture.add_lambda(fixture.root)?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidSymbol(foreign))
    );
    Ok(())
}

#[test]
fn resource_views_reject_sparse_identity_indices() -> Result<(), Box<dyn Error>> {
    let mut symbol_fixture = Fixture::new(10)?;
    let sparse_symbol = SymbolId::try_from_index(symbol_fixture.form.compilation_unit(), 1)?;
    let _ = symbol_fixture.symbols.insert(sparse_symbol);
    let function = symbol_fixture.add_lambda(symbol_fixture.root)?;
    let cfg = return_cfg(symbol_fixture.form, function)?;
    assert_eq!(
        symbol_fixture.verify(&cfg),
        Err(VerifyError::InvalidSymbol(sparse_symbol))
    );

    let mut value_fixture = Fixture::new(11)?;
    let sparse_value = ValueId::try_from_index(value_fixture.form, 1)?;
    let _ = value_fixture.values.insert(sparse_value);
    let function = value_fixture.add_lambda(value_fixture.root)?;
    let cfg = return_cfg(value_fixture.form, function)?;
    assert_eq!(
        value_fixture.verify(&cfg),
        Err(VerifyError::InvalidValue(sparse_value))
    );

    let mut constant_fixture = Fixture::new(12)?;
    let sparse_constant = TypeSpecConstId::try_from_index(constant_fixture.form, 1)?;
    let _ = constant_fixture.constants.insert(sparse_constant);
    let function = constant_fixture.add_lambda(constant_fixture.root)?;
    let cfg = return_cfg(constant_fixture.form, function)?;
    assert_eq!(
        constant_fixture.verify(&cfg),
        Err(VerifyError::InvalidTypeSpecConstant(sparse_constant))
    );
    Ok(())
}

#[test]
fn a_nonbinder_body_cannot_change_scope() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(13)?;
    let child_scope = fixture.bindings.push_scope(fixture.root)?;
    let child = fixture.add_node(child_scope, NodeKind::Literal(node::Literal::Nil))?;
    let function = fixture.add_node(
        fixture.root,
        NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope: fixture.root,
            body: vec![child],
        },
    )?;
    let cfg = return_cfg(fixture.form, function)?;
    assert!(matches!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidScope(_))
    ));
    Ok(())
}
