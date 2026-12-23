use super::*;
use ncl_compiler_front::GoTag;
use ncl_hir::{HirForm, NodeId, Terminator};

#[test]
fn lambda_default_nonlocal_go_inherits_enclosing_cleanup_context() -> TestResult<()> {
    let (id, mut builder, _) = context(219);
    let out = user_symbol("OUT");
    let mut lambda_list = LambdaList::new();
    lambda_list.optional.push(OptionalParam {
        name: ParamName::Symbol(user_symbol("X")),
        default: Some(Expr::Go {
            tag: GoTag::Symbol(out.clone()),
        }),
        supplied_p: None,
    });
    let lambda = LambdaExpr {
        lambda_list,
        declarations: vec![],
        docstring: None,
        body: vec![nil()],
    };
    let protected = Expr::Call {
        operator: Operator::Lambda(Box::new(lambda)),
        arguments: vec![],
    };
    let expr = Expr::Tagbody(vec![
        TagbodyItem::Form(Expr::UnwindProtect {
            protected: Box::new(protected),
            cleanup: vec![nil()],
        }),
        TagbodyItem::Tag(GoTag::Symbol(out)),
    ]);
    let form = build(&mut builder, id, &expr, "lambda default nonlocal go")?;
    assert!(form.nodes().iter().any(|(_, node)| matches!(&node.kind, NodeKind::NonLocalExit { cleanups, .. } if cleanups.len() == 1)));
    form.verify(builder.symbols())?;
    Ok(())
}

fn tagbody_entry_terminator(form: &HirForm, tagbody: NodeId) -> TestResult<&Terminator> {
    let function = form
        .control_flow()
        .function(tagbody)
        .ok_or_else(|| std::io::Error::other("TAGBODY function flow is missing"))?;
    let entry = form
        .control_flow()
        .block(function.entry())
        .ok_or_else(|| std::io::Error::other("TAGBODY entry block is missing"))?;
    Ok(entry.terminator())
}

#[test]
fn nested_tagbody_go_targets_the_enclosing_tagbody() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(119);
    let out = fixture.user("OUT");
    let go = fixture.form("GO", &[out]);
    let inner = fixture.form("TAGBODY", &[go]);
    let outer = fixture.form("TAGBODY", &[inner, out, Word::NIL]);
    let expr = fixture.expand(outer)?;
    let source = "(tagbody (tagbody (go out)) out nil)";

    // CLHS TAGBODY allows GO to transfer to an enclosing lexically visible tag.
    // CLHS HyperSpec Body/s_tagbod
    let form = build(&mut builder, id, &expr, source)?;
    let exit_target = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::NonLocalExit {
                target: ExitTarget::Tag(target),
                ..
            } => Some(*target),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("nested GO did not become a non-local Tag exit"))?;
    let outer_target = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::Tagbody { tags, .. } => tags.iter().find_map(|tag| {
                builder
                    .symbols()
                    .get(tag.name)
                    .is_some_and(|symbol| symbol.name() == "OUT")
                    .then_some(tag.block)
            }),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("outer OUT tag is missing from the HIR"))?;

    assert_eq!(exit_target, outer_target);
    let inner_tagbody = form
        .nodes()
        .iter()
        .find_map(|(index, node)| {
            let NodeKind::Tagbody { forms, .. } = &node.kind else {
                return None;
            };
            let has_outer_go = forms.iter().any(|form_id| {
                matches!(
                    form.nodes().get(*form_id).map(|node| &node.kind),
                    Some(NodeKind::NonLocalExit {
                        target: ExitTarget::Tag(target),
                        ..
                    }) if *target == outer_target
                )
            });
            has_outer_go
                .then(|| NodeId::try_from_index(id, index).ok())
                .flatten()
        })
        .ok_or_else(|| std::io::Error::other("inner TAGBODY with the non-local GO is missing"))?;
    assert!(matches!(
        tagbody_entry_terminator(&form, inner_tagbody)?,
        Terminator::NonLocalExit {
            target: ExitTarget::Tag(target),
            values,
            cleanups,
        } if *target == outer_target && values.is_empty() && cleanups.is_empty()
    ));
    Ok(())
}

#[test]
fn closure_go_crossing_unwind_protect_keeps_its_cleanup() -> TestResult<()> {
    let (id, mut builder, _) = context(120);
    let out = user_symbol("OUT");
    let lambda = LambdaExpr {
        lambda_list: LambdaList::new(),
        declarations: Vec::new(),
        docstring: None,
        body: vec![Expr::Go {
            tag: GoTag::Symbol(out.clone()),
        }],
    };
    let protected = Expr::Call {
        operator: Operator::Lambda(Box::new(lambda)),
        arguments: Vec::new(),
    };
    let expr = Expr::Tagbody(vec![
        TagbodyItem::Form(Expr::UnwindProtect {
            protected: Box::new(protected),
            cleanup: vec![nil()],
        }),
        TagbodyItem::Tag(GoTag::Symbol(out)),
        TagbodyItem::Form(nil()),
    ]);
    let source = "(tagbody (unwind-protect ((lambda () (go out))) nil) out nil)";

    // CLHS TAGBODY permits closure GO within the tagbody's dynamic extent.
    // UNWIND-PROTECT runs its cleanup before a GO transfer exits the protected form.
    // CLHS HyperSpec Body/s_tagbod
    // CLHS HyperSpec Body/s_unwind
    let form = build(&mut builder, id, &expr, source)?;
    let (exit_target, exit_cleanups) = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::NonLocalExit {
                target: ExitTarget::Tag(target),
                cleanups,
                ..
            } => Some((*target, cleanups.clone())),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("closure GO did not become a non-local Tag exit"))?;
    let protected_cleanup = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::UnwindProtect { cleanup, .. } => Some(*cleanup),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("UNWIND-PROTECT cleanup is missing from the HIR"))?;
    let outer_target = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::Tagbody { tags, .. } => tags.iter().find_map(|tag| {
                builder
                    .symbols()
                    .get(tag.name)
                    .is_some_and(|symbol| symbol.name() == "OUT")
                    .then_some(tag.block)
            }),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("outer OUT tag is missing from the HIR"))?;

    assert_eq!(exit_target, outer_target);
    assert_eq!(exit_cleanups, vec![protected_cleanup]);
    Ok(())
}

#[test]
fn block_exit_through_a_tagbody_keeps_its_cleanup_terminator() -> TestResult<()> {
    let (id, mut builder, _) = context(131);
    let name = user_symbol("DONE");
    let protected = Expr::Tagbody(vec![TagbodyItem::Form(Expr::ReturnFrom {
        name: name.clone(),
        value: Some(Box::new(Expr::Constant(Literal::fixnum(23)))),
    })]);
    let expr = Expr::Block {
        name,
        body: vec![Expr::UnwindProtect {
            protected: Box::new(protected),
            cleanup: vec![nil()],
        }],
    };
    let form = build(
        &mut builder,
        id,
        &expr,
        "(block done (unwind-protect (tagbody (return-from done 23)) nil))",
    )?;
    let cleanup = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::UnwindProtect { cleanup, .. } => Some(*cleanup),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("UNWIND-PROTECT cleanup is missing"))?;
    let (tagbody, exit) = form
        .nodes()
        .iter()
        .find_map(|(index, node)| {
            let NodeKind::Tagbody { forms, .. } = &node.kind else {
                return None;
            };
            let exit = forms.iter().find_map(|form_id| {
                matches!(
                    form.nodes().get(*form_id).map(|node| &node.kind),
                    Some(NodeKind::NonLocalExit {
                        target: ExitTarget::Block(_),
                        ..
                    })
                )
                .then_some(*form_id)
            })?;
            Some((NodeId::try_from_index(id, index).ok()?, exit))
        })
        .ok_or_else(|| std::io::Error::other("BLOCK exit in TAGBODY is missing"))?;
    let Some(NodeKind::NonLocalExit {
        target: ExitTarget::Block(target),
        values,
        cleanups,
    }) = form.nodes().get(exit).map(|node| &node.kind)
    else {
        return Err(std::io::Error::other("BLOCK exit node is missing").into());
    };
    let named_block = form
        .nodes()
        .iter()
        .find_map(|(index, node)| match &node.kind {
            NodeKind::Block { name, .. }
                if builder
                    .symbols()
                    .get(*name)
                    .is_some_and(|symbol| symbol.name() == "DONE") =>
            {
                NodeId::try_from_index(id, index).ok()
            }
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("named DONE block is missing"))?;

    // CLHS requires an enclosing UNWIND-PROTECT cleanup to run before RETURN-FROM exits its BLOCK.
    // CLHS HyperSpec Body/s_block
    // CLHS HyperSpec Body/s_unwind
    assert_eq!(*target, named_block);
    assert!(matches!(
        values.as_slice(),
        [value] if matches!(
            form.nodes().get(*value).map(|node| &node.kind),
            Some(NodeKind::Literal(ncl_hir::Literal::Number(
                ncl_hir::NumberLiteral::Fixnum(23)
            )))
        )
    ));
    assert_eq!(cleanups, &[cleanup]);
    assert!(matches!(
        tagbody_entry_terminator(&form, tagbody)?,
        Terminator::NonLocalExit {
            target: ExitTarget::Block(actual),
            values: actual_values,
            cleanups: actual_cleanups,
        } if actual == target && actual_values == values && actual_cleanups == cleanups
    ));
    Ok(())
}

#[test]
fn dynamic_throw_through_a_tagbody_keeps_its_cleanup_terminator() -> TestResult<()> {
    let (id, mut builder, _) = context(132);
    let tag = Expr::Constant(Literal::fixnum(7));
    let protected = Expr::Tagbody(vec![TagbodyItem::Form(Expr::Throw {
        tag: Box::new(tag.clone()),
        value: Box::new(Expr::Constant(Literal::fixnum(9))),
    })]);
    let expr = Expr::Catch {
        tag: Box::new(tag),
        body: vec![Expr::UnwindProtect {
            protected: Box::new(protected),
            cleanup: vec![nil()],
        }],
    };
    let form = build(
        &mut builder,
        id,
        &expr,
        "(catch 7 (unwind-protect (tagbody (throw 7 9)) nil))",
    )?;
    let cleanup = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::UnwindProtect { cleanup, .. } => Some(*cleanup),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("UNWIND-PROTECT cleanup is missing"))?;
    let (tagbody, exit) = form
        .nodes()
        .iter()
        .find_map(|(index, node)| {
            let NodeKind::Tagbody { forms, .. } = &node.kind else {
                return None;
            };
            let exit = forms.iter().find_map(|form_id| {
                matches!(
                    form.nodes().get(*form_id).map(|node| &node.kind),
                    Some(NodeKind::NonLocalExit {
                        target: ExitTarget::Dynamic(_),
                        ..
                    })
                )
                .then_some(*form_id)
            })?;
            Some((NodeId::try_from_index(id, index).ok()?, exit))
        })
        .ok_or_else(|| std::io::Error::other("dynamic exit in TAGBODY is missing"))?;
    let Some(NodeKind::NonLocalExit {
        target: ExitTarget::Dynamic(target),
        values,
        cleanups,
    }) = form.nodes().get(exit).map(|node| &node.kind)
    else {
        return Err(std::io::Error::other("dynamic exit node is missing").into());
    };

    // CLHS THROW exits to the matching CATCH and runs cleanup forms crossed during the transfer.
    // CLHS HyperSpec Body/s_throw
    // CLHS HyperSpec Body/s_unwind
    assert!(matches!(
        values.as_slice(),
        [value] if matches!(
            form.nodes().get(*value).map(|node| &node.kind),
            Some(NodeKind::Literal(ncl_hir::Literal::Number(
                ncl_hir::NumberLiteral::Fixnum(9)
            )))
        )
    ));
    assert_eq!(cleanups, &[cleanup]);
    assert!(matches!(
        tagbody_entry_terminator(&form, tagbody)?,
        Terminator::NonLocalExit {
            target: ExitTarget::Dynamic(actual),
            values: actual_values,
            cleanups: actual_cleanups,
        } if actual == target && actual_values == values && actual_cleanups == cleanups
    ));
    Ok(())
}
