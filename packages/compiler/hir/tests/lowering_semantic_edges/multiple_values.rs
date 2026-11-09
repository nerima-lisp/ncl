use super::*;

#[test]
fn block_return_from_preserves_all_produced_values() -> TestResult<()> {
    let (form, mut builder, mut symbols) =
        context(0, "(block result (return-from result (values 17 23)))")?;
    let scope = builder.root_scope();
    let name = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "RESULT",
    )?;
    let first = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Fixnum(17)),
    )?;
    let second = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Fixnum(23)),
    )?;
    let values = builder.alloc_node(
        scope,
        NodeKind::MultipleValues(MultipleValueOperation::Produce {
            values: vec![first, second],
        }),
    )?;
    let target_index = builder
        .nodes_mut()
        .len()
        .checked_add(1)
        .ok_or_else(|| std::io::Error::other("HIR node index overflow"))?;
    let target = NodeId::try_from_index(form, target_index)?;
    let exit = builder.alloc_node(
        scope,
        NodeKind::ReturnFrom {
            target,
            value: Some(values),
        },
    )?;
    let block = builder.alloc_node(
        scope,
        NodeKind::Block {
            name,
            body: vec![exit],
        },
    )?;
    assert_eq!(block, target);
    builder.add_root(block)?;

    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;
    let lowered = ncl_hir::lower::lower(&verified)?;

    let produced = lowered
        .entry
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::SetMultipleValues { values } => Some(values),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("produced value list is missing"))?;
    assert_eq!(produced.len(), 2);
    assert_eq!(
        constant_for_value(&lowered.entry, produced[0]),
        Some(&Constant::Fixnum(17))
    );
    assert_eq!(
        constant_for_value(&lowered.entry, produced[1]),
        Some(&Constant::Fixnum(23))
    );

    let captured = named_call_result(&lowered.entry, "NCL-EXT", "CAPTURE-MULTIPLE-VALUES")
        .ok_or_else(|| std::io::Error::other("block exit does not capture multiple values"))?;
    let capture_args = named_call_arguments(&lowered.entry, "NCL-EXT", "CAPTURE-MULTIPLE-VALUES")
        .ok_or_else(|| std::io::Error::other("capture arguments are missing"))?;
    assert_eq!(
        capture_args
            .get(1)
            .and_then(|value| constant_for_value(&lowered.entry, *value)),
        Some(&Constant::Fixnum(17))
    );
    let restored = named_call_result(&lowered.entry, "COMMON-LISP", "VALUES-LIST")
        .ok_or_else(|| std::io::Error::other("block exit does not restore its values"))?;
    assert!(lowered.entry.blocks.iter().any(|block| {
        matches!(&block.terminator, Terminator::Return { values } if values.first() == Some(&restored))
    }));
    assert_ne!(captured, restored);
    // RETURN-FROM transfers all values produced by its result form; CLHS HyperSpec Body/s_block.
    Ok(())
}
