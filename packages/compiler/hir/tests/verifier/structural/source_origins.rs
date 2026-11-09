use super::*;

#[test]
fn node_rejects_an_unknown_source_origin() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(15)?;
    let function = fixture.add_lambda(fixture.root)?;
    let missing = SourceOriginId::try_from_index(fixture.form, 1)?;
    fixture.nodes.allocate(Node {
        scope: fixture.root,
        origin: missing,
        kind: NodeKind::Literal(node::Literal::Nil),
    })?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidOrigin(missing))
    );
    Ok(())
}

#[test]
fn source_expansion_requires_an_existing_parent() -> Result<(), Box<dyn Error>> {
    let form = form(16);
    let mut files = source::SourceFiles::new(form.compilation_unit());
    let file = files.add("hir-test.lisp", "x")?;
    let span = files.span(file, 0, 1)?;
    let mut origins = source::SourceOrigins::new(form);
    let missing_parent = SourceOriginId::try_from_index(form, 0)?;
    let transform = source::SourceTransform::new(
        source::SourceTransformKind::MacroExpansion,
        SymbolId::try_from_index(form.compilation_unit(), 0)?,
    );
    assert!(matches!(
        origins.add_expansion(&files, file, span, missing_parent, transform),
        Err(source::SourceError::UnknownOrigin(_))
    ));
    assert!(origins.is_empty());
    Ok(())
}

#[test]
fn expansion_origins_require_a_registered_transform_symbol() -> Result<(), Box<dyn Error>> {
    let mut valid = Fixture::new(23)?;
    let transform = valid.insert_symbols_through(0)?;
    let origin = add_expansion_origin(&mut valid, transform)?;
    let _ = valid.nodes.allocate(Node {
        scope: valid.root,
        origin,
        kind: NodeKind::Literal(node::Literal::Nil),
    })?;
    let function = valid.add_lambda(valid.root)?;
    let cfg = return_cfg(valid.form, function)?;
    assert_eq!(valid.verify(&cfg), Ok(()));

    let mut invalid = Fixture::new(24)?;
    let transform = SymbolId::try_from_index(invalid.form.compilation_unit(), 1)?;
    let origin = add_expansion_origin(&mut invalid, transform)?;
    let _ = invalid.nodes.allocate(Node {
        scope: invalid.root,
        origin,
        kind: NodeKind::Literal(node::Literal::Nil),
    })?;
    let function = invalid.add_lambda(invalid.root)?;
    let cfg = return_cfg(invalid.form, function)?;
    assert_eq!(
        invalid.verify(&cfg),
        Err(VerifyError::InvalidSymbol(transform))
    );
    Ok(())
}

#[test]
fn check_type_diagnostic_origin_must_match_the_node_origin() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(29)?;
    let transform = fixture.insert_symbols_through(0)?;
    let diagnostic_origin = add_expansion_origin(&mut fixture, transform)?;
    let value = ValueId::try_from_index(fixture.form, 0)?;
    let producer = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let expected = TypeSpecConstId::try_from_index(fixture.form, 0)?;
    let _ = fixture.values.insert(value);
    let _ = fixture.value_producers.insert(value, producer);
    let _ = fixture.constants.insert(expected);
    let check = fixture.add_node(
        fixture.root,
        NodeKind::CheckType {
            value,
            accepted_type: fixture.types.any(),
            expected_type: expected,
            source_origin: diagnostic_origin,
        },
    )?;
    let function = fixture.add_lambda(fixture.root)?;
    let cfg = conditional_cfg(fixture.form, function, check, false, &[producer], &[])?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CheckTypeOriginMismatch(check))
    );
    Ok(())
}
