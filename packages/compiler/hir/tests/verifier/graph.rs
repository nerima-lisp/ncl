use std::error::Error;

use super::control;
use super::{Fixture, NodeKind, VerifyError, node};

#[test]
fn go_operation_must_match_its_tagbody_context() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(56)?;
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
    let tag_name = fixture.insert_symbols_through(0)?;
    let mut cfg = control::ControlFlowBuilder::new(fixture.form);
    cfg.begin_function(tagbody)?;
    let target = cfg.create_block(tagbody)?;
    cfg.set_terminator(target, control::Terminator::Unreachable)?;
    cfg.begin_function(other_tagbody)?;
    let other_entry = cfg.create_block(other_tagbody)?;
    let go = fixture.add_node(fixture.root, NodeKind::Go { target })?;
    cfg.append_operation(other_entry, go)?;
    cfg.set_terminator(
        other_entry,
        control::Terminator::Return { values: Vec::new() },
    )?;
    let cfg = cfg.finish()?;

    if let Some(node) = fixture.nodes.get_mut(tagbody) {
        node.kind = NodeKind::Tagbody {
            tags: vec![node::TagbodyTag {
                name: tag_name,
                block: target,
            }],
            forms: vec![go],
        };
    } else {
        return Err("tagbody node was not allocated".into());
    }
    fixture.roots.extend([tagbody, other_tagbody]);

    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::InvalidTagTarget(target))
    );
    Ok(())
}
