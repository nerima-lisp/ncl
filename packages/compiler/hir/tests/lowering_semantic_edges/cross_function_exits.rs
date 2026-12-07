use super::*;

#[test]
fn verified_cross_function_return_from_reports_its_lowering_limit() -> TestResult<()> {
    let (form, mut builder, mut symbols) =
        context(7, "(block outer (lambda () (return-from outer 1)))")?;
    let definition_scope = builder.root_scope();
    let body_scope = builder.bindings_mut().push_scope(definition_scope)?;
    let name = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "OUTER",
    )?;
    let exit_value = literal(
        &mut builder,
        body_scope,
        Literal::Number(NumberLiteral::Fixnum(1)),
    )?;
    let target_index = builder
        .nodes_mut()
        .len()
        .checked_add(2)
        .ok_or_else(|| std::io::Error::other("HIR node index overflow"))?;
    let target = NodeId::try_from_index(form, target_index)?;
    let exit = builder.alloc_node(
        body_scope,
        NodeKind::ReturnFrom {
            target,
            value: Some(exit_value),
        },
    )?;
    let lambda = builder.alloc_node(
        definition_scope,
        NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope,
            body: vec![exit],
        },
    )?;
    let block = builder.alloc_node(
        definition_scope,
        NodeKind::Block {
            name,
            body: vec![lambda],
        },
    )?;
    assert_eq!(block, target);
    builder.add_root(block)?;

    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;
    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::Unrepresentable {
            node,
            operation: "return-from-cross-function-block",
        }) if node == exit
    ));
    Ok(())
}

#[test]
fn verified_cross_function_nonlocal_exit_reports_its_lowering_limit() -> TestResult<()> {
    let (form, mut builder, mut symbols) = context(22, "cross-function nonlocal exit")?;
    let root = builder.root_scope();
    let child = builder.bindings_mut().push_scope(root)?;
    let name = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "OUTER",
    )?;
    let value = literal(
        &mut builder,
        child,
        Literal::Number(NumberLiteral::Fixnum(1)),
    )?;
    let target_index = builder
        .nodes_mut()
        .len()
        .checked_add(2)
        .ok_or("node index overflow")?;
    let target = NodeId::try_from_index(form, target_index)?;
    let exit = builder.alloc_node(
        child,
        NodeKind::NonLocalExit {
            target: ncl_hir::ExitTarget::Block(target),
            values: vec![value],
            cleanups: Vec::new(),
        },
    )?;
    let lambda = builder.alloc_node(
        root,
        NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope: child,
            body: vec![exit],
        },
    )?;
    let block = builder.alloc_node(
        root,
        NodeKind::Block {
            name,
            body: vec![lambda],
        },
    )?;
    assert_eq!(target, block);
    builder.add_root(block)?;
    let form = builder.finish()?;
    assert!(matches!(ncl_hir::lower::lower(&form.verify(&symbols)?),
        Err(ncl_hir::lower::LowerError::Unrepresentable {
            node, operation: "non-local-exit-cross-function-block"
        }) if node == exit));
    Ok(())
}
