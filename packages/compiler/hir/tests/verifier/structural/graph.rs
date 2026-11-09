use super::*;

#[test]
fn cyclic_evaluation_graph_is_rejected_without_following_identity_edges()
-> Result<(), Box<dyn Error>> {
    let mut cycle = Fixture::new(51)?;
    let function = cycle.add_lambda(cycle.root)?;
    let sequence = cycle.add_node(
        cycle.root,
        NodeKind::Sequence {
            body_scope: cycle.root,
            forms: Vec::new(),
        },
    )?;
    if let Some(node) = cycle.nodes.get_mut(sequence) {
        node.kind = NodeKind::Sequence {
            body_scope: cycle.root,
            forms: vec![sequence],
        };
    } else {
        return Err("sequence node was not allocated".into());
    }
    cycle.roots.push(sequence);
    let cfg = return_cfg(cycle.form, function)?;
    assert_eq!(cycle.verify(&cfg), Err(VerifyError::CyclicNode(sequence)));

    let mut identity = Fixture::new(52)?;
    let function = identity.add_lambda(identity.root)?;
    let name = identity.insert_symbols_through(0)?;
    let block = identity.add_node(
        identity.root,
        NodeKind::Block {
            name,
            body: Vec::new(),
        },
    )?;
    let return_from = identity.add_node(
        identity.root,
        NodeKind::ReturnFrom {
            target: block,
            value: None,
        },
    )?;
    if let Some(node) = identity.nodes.get_mut(block) {
        node.kind = NodeKind::Block {
            name,
            body: vec![return_from],
        };
    } else {
        return Err("block node was not allocated".into());
    }
    identity.roots.push(block);
    let cfg = return_cfg(identity.form, function)?;
    assert_eq!(identity.verify(&cfg), Ok(()));
    Ok(())
}
