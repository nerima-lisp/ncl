use super::*;

#[test]
fn unbound_global_reference_has_a_bound_symbol_value_slow_path() -> TestResult<()> {
    let (form, mut builder, mut symbols) = context(4, "unbound-global")?;
    let scope = builder.root_scope();
    let symbol = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "UNBOUND-GLOBAL",
    )?;
    let reference = builder.alloc_node(
        scope,
        NodeKind::VariableReference {
            target: VariableTarget::Global(symbol),
        },
    )?;
    builder.add_root(reference)?;

    let form = builder.finish()?;
    let verified = form.verify(&symbols)?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    assert!(lowered.entry.constants.contains(&Constant::Unbound));
    let slow_block = lowered.entry.blocks.iter().find_map(|block| {
        let Terminator::Branch { then_target, .. } = &block.terminator else {
            return None;
        };
        named_call_in_block(
            &lowered.entry,
            *then_target,
            "NCL-EXT",
            "BOUND-SYMBOL-VALUE",
        )
        .map(|_| *then_target)
    });
    assert!(
        slow_block.is_some(),
        "unbound branch calls BOUND-SYMBOL-VALUE"
    );
    // Reading an unbound variable signals UNBOUND-VARIABLE; CLHS HyperSpec Body/03_abaa.
    Ok(())
}
