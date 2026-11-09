use super::*;

#[test]
fn cleanup_reference_must_be_enclosed_by_its_region() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(14)?;
    let function = fixture.add_lambda(fixture.root)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let exit = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let protected = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected,
            cleanup_forms: Vec::new(),
        },
    )?;
    fixture.roots.extend([exit, region]);
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CleanupNotEnclosingExit {
            node: exit,
            cleanup,
        })
    );
    Ok(())
}

#[test]
fn cleanup_in_protected_form_encloses_its_exit() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(45)?;
    let function = fixture.add_lambda(fixture.root)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let exit = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: exit,
            cleanup_forms: Vec::new(),
        },
    )?;
    if let Some(node) = fixture.nodes.get_mut(function) {
        node.kind = NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope: fixture.root,
            body: vec![region],
        };
    } else {
        return Err("lambda node was not allocated".into());
    }
    fixture.roots.push(function);
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(function)?;
    let entry = cfg.create_block(function)?;
    cfg.append_operation(entry, exit)?;
    cfg.set_terminator(
        entry,
        control::Terminator::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let cfg = cfg.finish()?;
    assert_eq!(fixture.verify(&cfg), Ok(()));
    Ok(())
}

#[test]
fn cfg_only_nonlocal_exit_cannot_claim_an_unproven_cleanup() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(54)?;
    let function = fixture.add_lambda(fixture.root)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let protected = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected,
            cleanup_forms: Vec::new(),
        },
    )?;
    fixture.roots.push(region);
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(function)?;
    let entry = cfg.create_block(function)?;
    cfg.set_terminator(
        entry,
        control::Terminator::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let cfg = cfg.finish()?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CleanupNotEnclosingExit {
            node: function,
            cleanup,
        })
    );
    Ok(())
}

#[test]
fn cfg_only_nonlocal_exit_cannot_claim_tagbody_owner_cleanup() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(58)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let tagbody = fixture.add_node(
        fixture.root,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: tagbody,
            cleanup_forms: Vec::new(),
        },
    )?;
    fixture.roots.push(region);
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(tagbody)?;
    let entry = cfg.create_block(tagbody)?;
    cfg.set_terminator(
        entry,
        control::Terminator::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let cfg = cfg.finish()?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CleanupNotEnclosingExit {
            node: tagbody,
            cleanup,
        })
    );
    Ok(())
}

#[test]
fn cleanup_forms_do_not_inherit_their_own_cleanup() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(46)?;
    let function = fixture.add_lambda(fixture.root)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let protected = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let exit = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected,
            cleanup_forms: vec![exit],
        },
    )?;
    fixture.roots.push(region);
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CleanupNotEnclosingExit {
            node: exit,
            cleanup,
        })
    );
    Ok(())
}

#[test]
fn shared_exit_must_be_enclosed_on_every_incoming_path() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(47)?;
    let function = fixture.add_lambda(fixture.root)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let exit = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: exit,
            cleanup_forms: Vec::new(),
        },
    )?;
    let outside = fixture.add_node(
        fixture.root,
        NodeKind::Sequence {
            body_scope: fixture.root,
            forms: vec![exit],
        },
    )?;
    fixture.roots.extend([region, outside]);
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::CleanupNotEnclosingExit {
            node: exit,
            cleanup,
        })
    );
    Ok(())
}

#[test]
fn closure_exit_can_reference_a_lexically_enclosing_cleanup() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(48)?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let tag = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let function_body = fixture.add_node(
        fixture.root,
        NodeKind::NonLocalExit {
            target: control::ExitTarget::Dynamic(tag),
            values: Vec::new(),
            cleanups: vec![cleanup],
        },
    )?;
    let lambda = fixture.add_node(
        fixture.root,
        NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope: fixture.root,
            body: vec![function_body],
        },
    )?;
    let region = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: lambda,
            cleanup_forms: Vec::new(),
        },
    )?;
    fixture.roots.push(region);
    let cfg = return_cfg(fixture.form, lambda)?;
    assert_eq!(fixture.verify(&cfg), Ok(()));
    Ok(())
}

#[test]
fn unwind_protect_cleanup_ids_must_be_unique() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(22)?;
    let function = fixture.add_lambda(fixture.root)?;
    let cleanup = CleanupId::try_from_index(fixture.form, 0)?;
    let first_protected = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let second_protected = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let _ = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: first_protected,
            cleanup_forms: Vec::new(),
        },
    )?;
    let _ = fixture.add_node(
        fixture.root,
        NodeKind::UnwindProtect {
            cleanup,
            protected: second_protected,
            cleanup_forms: Vec::new(),
        },
    )?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidCleanup(cleanup))
    );
    Ok(())
}
