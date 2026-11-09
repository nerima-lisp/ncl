use super::*;

#[test]
fn function_exit_target_rejects_a_non_function_node() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(49)?;
    let function = fixture.add_lambda(fixture.root)?;
    let target = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let _ = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Function(target),
            values: Vec::new(),
            cleanups: Vec::new(),
        },
    )?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidExitTarget(target))
    );
    Ok(())
}

#[test]
fn function_exit_target_is_rejected_even_when_it_names_a_lambda() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(56)?;
    let function = fixture.add_lambda(fixture.root)?;
    let _ = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Function(function),
            values: Vec::new(),
            cleanups: Vec::new(),
        },
    )?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidExitTarget(function))
    );
    Ok(())
}

#[test]
fn control_flow_owner_must_be_a_function_or_tagbody() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(57)?;
    let owner = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(owner)?;
    let entry = cfg.create_block(owner)?;
    cfg.set_terminator(entry, control::Terminator::Unreachable)?;
    let cfg = cfg.finish()?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidFunctionFlow(owner))
    );
    Ok(())
}

#[test]
fn tagbody_tag_block_must_belong_to_its_function_flow() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(55)?;
    let tagbody = fixture.add_node(
        fixture.root,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let other_tagbody = fixture.add_node(
        fixture.root,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let name = fixture.insert_symbols_through(0)?;
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(tagbody)?;
    let tagbody_entry = cfg.create_block(tagbody)?;
    cfg.set_terminator(tagbody_entry, control::Terminator::Unreachable)?;
    cfg.begin_function(other_tagbody)?;
    let foreign_tag = cfg.create_block(other_tagbody)?;
    cfg.set_terminator(foreign_tag, control::Terminator::Unreachable)?;
    let cfg = cfg.finish()?;
    if let Some(node) = fixture.nodes.get_mut(tagbody) {
        node.kind = NodeKind::Tagbody {
            tags: vec![node::TagbodyTag {
                name,
                block: foreign_tag,
            }],
            forms: Vec::new(),
        };
    } else {
        return Err("tagbody node was not allocated".into());
    }
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidTagTarget(foreign_tag))
    );
    Ok(())
}

#[test]
fn nonlocal_tag_exit_must_target_an_active_tagbody_flow() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(50)?;
    let target_owner = fixture.add_node(
        fixture.root,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let source_owner = fixture.add_node(
        fixture.root,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let target = ncl_hir::BlockId::try_from_index(fixture.form, 0)?;
    let target_name = fixture.insert_symbols_through(0)?;
    if let Some(node) = fixture.nodes.get_mut(target_owner) {
        node.kind = NodeKind::Tagbody {
            tags: vec![node::TagbodyTag {
                name: target_name,
                block: target,
            }],
            forms: Vec::new(),
        };
    } else {
        return Err("target tagbody was not allocated".into());
    }
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(target_owner)?;
    let target_entry = cfg.create_block(target_owner)?;
    cfg.set_terminator(target_entry, control::Terminator::Unreachable)?;
    cfg.begin_function(source_owner)?;
    let source_entry = cfg.create_block(source_owner)?;
    cfg.set_terminator(
        source_entry,
        control::Terminator::NonLocalExit {
            target: control::ExitTarget::Tag(target),
            values: Vec::new(),
            cleanups: Vec::new(),
        },
    )?;
    let cfg = cfg.finish()?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidTagTarget(target))
    );
    Ok(())
}
