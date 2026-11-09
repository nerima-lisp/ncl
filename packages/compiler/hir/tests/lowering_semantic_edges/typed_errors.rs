use super::*;

#[test]
fn verified_pathname_literal_returns_the_documented_lowering_error() -> TestResult<()> {
    let (_, mut builder, symbols) = context(5, "#P\"/tmp/item\"")?;
    let scope = builder.root_scope();
    let pathname = literal(
        &mut builder,
        scope,
        Literal::Pathname("/tmp/item".chars().collect()),
    )?;
    builder.add_root(pathname)?;
    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;

    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::Unrepresentable {
            node,
            operation: "pathname-literal",
        }) if node == pathname
    ));
    Ok(())
}

#[test]
fn verified_pathname_type_constant_returns_a_typed_lowering_error() -> TestResult<()> {
    let (_, mut builder, symbols) = context(6, "(the #P\"type\" 1)")?;
    let scope = builder.root_scope();
    let asserted_type = builder.types_mut().any();
    let expected_type =
        builder.add_type_spec_constant(Literal::Pathname("type".chars().collect()))?;
    let value = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Fixnum(1)),
    )?;
    let assertion = builder.alloc_node(
        scope,
        NodeKind::TypeAssertion {
            value,
            asserted_type,
            expected_type,
        },
    )?;
    builder.add_root(assertion)?;

    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;
    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::Unrepresentable {
            node,
            operation: "pathname-literal",
        }) if node == assertion
    ));
    Ok(())
}
