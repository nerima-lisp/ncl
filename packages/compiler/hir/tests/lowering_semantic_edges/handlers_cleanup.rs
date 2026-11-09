use super::*;

#[test]
fn throw_runs_unwind_cleanup_inside_the_valid_handler_regions() -> TestResult<()> {
    let (form, mut builder, mut symbols) =
        context(1, "(catch 77 (unwind-protect (throw 77 41) (cleanup)))")?;
    let scope = builder.root_scope();
    let cleanup_name = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "CLEANUP",
    )?;
    let tag = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Fixnum(77)),
    )?;
    let thrown = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Fixnum(41)),
    )?;
    let throw = builder.alloc_node(scope, NodeKind::Throw { tag, value: thrown })?;
    let cleanup_call = builder.alloc_node(
        scope,
        NodeKind::Call {
            target: CallTarget::Global(cleanup_name),
            arguments: Vec::new(),
        },
    )?;
    let cleanup = CleanupId::try_from_index(form, 0)?;
    let unwind = builder.alloc_node(
        scope,
        NodeKind::UnwindProtect {
            cleanup,
            protected: throw,
            cleanup_forms: vec![cleanup_call],
        },
    )?;
    let catch = builder.alloc_node(
        scope,
        NodeKind::Catch {
            tag,
            body: vec![unwind],
        },
    )?;
    builder.add_root(catch)?;

    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    let catch_region = lowered
        .entry
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::Catch)
        .ok_or_else(|| std::io::Error::other("CATCH handler region is missing"))?;
    let catch_tag = catch_region
        .catch_tag
        .ok_or_else(|| std::io::Error::other("CATCH tag value is missing"))?;
    assert_eq!(
        constant_for_value(&lowered.entry, catch_tag),
        Some(&Constant::Fixnum(77))
    );

    let unwind_region = lowered
        .entry
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::UnwindProtect)
        .ok_or_else(|| std::io::Error::other("UNWIND-PROTECT handler region is missing"))?;
    assert_eq!(unwind_region.cleanup, Some(unwind_region.handler));
    assert!(unwind_region.protected.iter().any(|block_id| {
        lowered
            .entry
            .blocks
            .iter()
            .find(|block| block.id == *block_id)
            .is_some_and(|block| {
                block.ops.iter().any(|operation| {
                    matches!(&operation.kind, OpKind::Builtin { name, .. } if name == "throw")
                })
            })
    }));
    assert!(
        named_call_in_block(
            &lowered.entry,
            unwind_region.handler,
            "COMMON-LISP-USER",
            "CLEANUP"
        )
        .is_some()
    );
    // UNWIND-PROTECT cleanup runs while THROW unwinds to CATCH; CLHS HyperSpec Body/s_unwind and Body/s_throw.
    Ok(())
}
