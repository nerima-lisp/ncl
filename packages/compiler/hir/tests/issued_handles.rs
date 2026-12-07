//! Builder-issued identities preserve ownership across HIR construction APIs.

#![deny(
    unreachable_pub,
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::as_conversions
)]

use std::error::Error;

use ncl_hir::binding::{
    BindingError, BindingKind, BindingNamespace, BindingUseKind, LocalFunctionKind,
};
use ncl_hir::control::{ControlError, ExitTarget, IssuedExitTarget, IssuedTerminator, Terminator};
use ncl_hir::{
    CompilationUnitId, FormError, FormId, HirFormBuilder, LambdaSignature, Literal, NodeKind,
    SourceFiles, SourceOrigins, SymbolId, SymbolTable,
};

const fn form(index: u32) -> FormId {
    FormId::new(CompilationUnitId::new(150), index)
}

fn form_builder(form: FormId) -> Result<HirFormBuilder, Box<dyn Error>> {
    let mut files = SourceFiles::new(form.compilation_unit());
    let file = files.add("issued-handles.lisp", "x")?;
    let span = files.span(file, 0, 1)?;
    let mut origins = SourceOrigins::new(form);
    let origin = origins.add_source(&files, file, span)?;
    Ok(HirFormBuilder::new(form, origins, origin)?)
}

const fn empty_signature() -> LambdaSignature {
    LambdaSignature {
        required: Vec::new(),
        optional: Vec::new(),
        rest: None,
        keys: Vec::new(),
        allow_other_keys: false,
        aux: Vec::new(),
    }
}

#[test]
fn issued_bindings_preserve_owner_and_record_node_uses() -> Result<(), Box<dyn Error>> {
    let form = form(0);
    let mut builder = form_builder(form)?;
    let root = builder.root_scope_handle();
    let child = builder.bindings_mut().push_scope_issued(&root)?;
    assert_eq!(
        builder
            .bindings_mut()
            .scope_parent_issued(&child)?
            .map(|scope| scope.id()),
        Some(root.id())
    );

    let variable_name = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let variable = builder
        .bindings_mut()
        .bind_variable_issued(&child, variable_name)?;
    assert_eq!(
        builder
            .bindings_mut()
            .resolve_variable_issued(&child, variable_name)?
            .map(|binding| binding.id()),
        Some(variable.id())
    );
    assert!(matches!(
        builder
            .bindings_mut()
            .bind_variable_issued(&child, variable_name),
        Err(BindingError::DuplicateName {
            scope,
            symbol,
            namespace,
        }) if scope == child.id()
            && symbol == variable_name
            && namespace == BindingNamespace::Variable
    ));

    let function_name = SymbolId::try_from_index(form.compilation_unit(), 1)?;
    let group = builder.bindings_mut().bind_local_functions_issued(
        &root,
        LocalFunctionKind::Flet,
        &[function_name],
    )?;
    let definition = group
        .definitions()
        .first()
        .ok_or("issued local-function definition is missing")?;
    let function = definition.binding();
    assert_eq!(
        builder.bindings_mut().binding_issued(function)?.kind(),
        BindingKind::LocalFunction
    );
    assert_eq!(
        builder
            .bindings_mut()
            .resolve_function_issued(group.body_scope(), function_name)?
            .map(|binding| binding.id()),
        Some(function.id())
    );

    let use_node = builder.alloc_node_issued(&root, NodeKind::Literal(Literal::True))?;
    builder
        .bindings_mut()
        .record_use_issued(&variable, &use_node, BindingUseKind::Read)?;
    builder
        .bindings_mut()
        .record_use_issued(&variable, &use_node, BindingUseKind::Write)?;
    let recorded = builder.bindings_mut().binding_issued(&variable)?;
    assert_eq!(recorded.reads(), &[use_node.id()]);
    assert_eq!(recorded.writes(), &[use_node.id()]);

    let mut peer = form_builder(form)?;
    let peer_scope = peer.root_scope_handle();
    assert!(matches!(
        builder
            .bindings_mut()
            .resolve_variable_issued(&peer_scope, variable_name),
        Err(BindingError::UnknownScope(actual)) if actual == peer_scope.id()
    ));
    let peer_binding = peer
        .bindings_mut()
        .bind_variable_issued(&peer_scope, variable_name)?;
    assert!(matches!(
        builder.bindings_mut().binding_issued(&peer_binding),
        Err(BindingError::UnknownBinding(actual)) if actual == peer_binding.id()
    ));
    let peer_node = peer.alloc_node_issued(&peer_scope, NodeKind::Literal(Literal::Nil))?;
    assert_eq!(
        builder
            .bindings_mut()
            .record_use_issued(&peer_binding, &use_node, BindingUseKind::Read),
        Err(BindingError::UnknownBinding(peer_binding.id()))
    );
    assert_eq!(
        builder
            .bindings_mut()
            .record_use_issued(&variable, &peer_node, BindingUseKind::Read,),
        Err(BindingError::ForeignUse(peer_node.id()))
    );
    Ok(())
}

#[test]
fn issued_form_and_cfg_handles_build_a_verified_lambda() -> Result<(), Box<dyn Error>> {
    let form = form(1);
    let mut builder = form_builder(form)?;
    let root = builder.root_scope_handle();
    let body_scope = builder.bindings_mut().push_scope_issued(&root)?;
    let body = builder.alloc_node_issued(&body_scope, NodeKind::Literal(Literal::True))?;
    assert_eq!(
        builder.node_kind_issued(&body)?,
        &NodeKind::Literal(Literal::True)
    );
    builder.set_node_kind_issued(&body, NodeKind::Literal(Literal::Nil))?;

    let function = builder.alloc_node_issued(
        &root,
        NodeKind::Lambda {
            parameters: Vec::new(),
            body_scope: body_scope.id(),
            body: vec![body.id()],
        },
    )?;
    builder.set_lambda_signature_for_lambda_issued(&function, empty_signature())?;
    builder.add_root_issued(&function)?;

    let flow = builder
        .control_flow_mut()
        .begin_function_issued(&function)?;
    let entry = builder.control_flow_mut().create_block_issued(&flow)?;
    builder
        .control_flow_mut()
        .append_operation_issued(&entry, &body)?;
    builder
        .control_flow_mut()
        .set_terminator_issued(&entry, IssuedTerminator::Return { values: Vec::new() })?;

    let mut peer = form_builder(form)?;
    let peer_scope = peer.root_scope_handle();
    let peer_node = peer.alloc_node_issued(&peer_scope, NodeKind::Literal(Literal::True))?;
    assert!(matches!(
        builder.alloc_node_issued(&peer_scope, NodeKind::Literal(Literal::Nil)),
        Err(FormError::ForeignScope(actual)) if actual == peer_scope.id()
    ));
    assert!(matches!(
        builder.node_kind_issued(&peer_node),
        Err(FormError::ForeignNode(actual)) if actual == peer_node.id()
    ));
    assert!(matches!(
        builder.set_node_kind_issued(&peer_node, NodeKind::Literal(Literal::Nil)),
        Err(FormError::ForeignNode(actual)) if actual == peer_node.id()
    ));
    assert!(matches!(
        builder.add_root_issued(&peer_node),
        Err(FormError::ForeignNode(actual)) if actual == peer_node.id()
    ));
    assert!(matches!(
        builder.set_lambda_signature_for_lambda_issued(&peer_node, empty_signature()),
        Err(FormError::ForeignNode(actual)) if actual == peer_node.id()
    ));

    let hir = builder.finish()?;
    assert_eq!(hir.roots(), &[function.id()]);
    let function_flow = hir
        .control_flow()
        .function(function.id())
        .ok_or("issued function flow is missing")?;
    assert_eq!(function_flow.entry(), entry.id());
    let entry_block = hir
        .control_flow()
        .block(entry.id())
        .ok_or("issued entry block is missing")?;
    assert_eq!(entry_block.operations(), &[body.id()]);
    assert_eq!(
        entry_block.terminator(),
        &Terminator::Return { values: Vec::new() }
    );
    assert!(
        hir.verify(&SymbolTable::new(form.compilation_unit()))
            .is_ok()
    );
    Ok(())
}

#[test]
fn issued_cfg_rejects_foreign_handles_and_terminated_blocks() -> Result<(), Box<dyn Error>> {
    let id = form(2);
    let mut builder = form_builder(id)?;
    let root = builder.root_scope_handle();
    let node = builder.alloc_node_issued(&root, NodeKind::Literal(Literal::True))?;
    let function = builder.control_flow_mut().begin_function_issued(&node)?;
    assert_eq!(function.id(), node.id());
    let block = builder.control_flow_mut().create_block_issued(&function)?;

    let mut peer = form_builder(id)?;
    let peer_root = peer.root_scope_handle();
    let peer_node = peer.alloc_node_issued(&peer_root, NodeKind::Literal(Literal::Nil))?;
    let peer_function = peer.control_flow_mut().begin_function_issued(&peer_node)?;
    let peer_block = peer
        .control_flow_mut()
        .create_block_issued(&peer_function)?;

    assert_eq!(
        builder
            .control_flow_mut()
            .begin_function_issued(&peer_node)
            .err(),
        Some(ControlError::ForeignFunction(peer_node.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .create_block_issued(&peer_function)
            .err(),
        Some(ControlError::ForeignFunction(peer_node.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .append_operation_issued(&peer_block, &node),
        Err(ControlError::ForeignBlock(peer_block.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .append_operation_issued(&block, &peer_node),
        Err(ControlError::ForeignNode(peer_node.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .set_terminator_issued(&peer_block, IssuedTerminator::Unreachable),
        Err(ControlError::ForeignBlock(peer_block.id()))
    );
    assert_eq!(
        builder.control_flow_mut().set_terminator_issued(
            &block,
            IssuedTerminator::Conditional {
                condition: peer_node,
                if_true: block.clone(),
                if_false: block.clone()
            }
        ),
        Err(ControlError::ForeignNode(peer_function.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .set_terminator_issued(&block, IssuedTerminator::Jump(peer_block.clone())),
        Err(ControlError::ForeignBlock(peer_block.id()))
    );
    for (if_true, if_false) in [
        (peer_block.clone(), block.clone()),
        (block.clone(), peer_block.clone()),
    ] {
        assert_eq!(
            builder.control_flow_mut().set_terminator_issued(
                &block,
                IssuedTerminator::Conditional {
                    condition: node.clone(),
                    if_true,
                    if_false
                },
            ),
            Err(ControlError::ForeignBlock(peer_block.id()))
        );
    }
    builder
        .control_flow_mut()
        .set_terminator_issued(&block, IssuedTerminator::Unreachable)?;
    assert_eq!(
        builder
            .control_flow_mut()
            .append_operation_issued(&block, &node),
        Err(ControlError::BlockAlreadyTerminated(block.id()))
    );
    assert_eq!(
        builder
            .control_flow_mut()
            .set_terminator_issued(&block, IssuedTerminator::Unreachable),
        Err(ControlError::BlockAlreadyTerminated(block.id()))
    );
    Ok(())
}

#[test]
fn issued_local_functions_obey_scope_and_reject_duplicate_names() -> Result<(), Box<dyn Error>> {
    let id = form(3);
    let mut builder = form_builder(id)?;
    let root = builder.root_scope_handle();
    let name = SymbolId::try_from_index(id.compilation_unit(), 0)?;
    let flet = builder.bindings_mut().bind_local_functions_issued(
        &root,
        LocalFunctionKind::Flet,
        &[name],
    )?;
    let flet_definition = flet.definitions().first().ok_or("missing flet")?;
    assert_eq!(flet_definition.symbol(), name);
    assert_eq!(flet_definition.definition_scope().id(), root.id());
    assert_eq!(
        builder
            .bindings_mut()
            .resolve_function_issued(flet_definition.definition_scope(), name,)?
            .map(|binding| binding.id()),
        None
    );
    assert_eq!(
        builder
            .bindings_mut()
            .resolve_function_issued(flet.body_scope(), name,)?
            .map(|binding| binding.id()),
        Some(flet_definition.binding().id())
    );

    let labels = builder.bindings_mut().bind_local_functions_issued(
        &root,
        LocalFunctionKind::Labels,
        &[name],
    )?;
    let definition = labels.definitions().first().ok_or("missing labels")?;
    assert_eq!(definition.definition_scope().id(), labels.body_scope().id());
    assert_eq!(
        builder
            .bindings_mut()
            .resolve_function_issued(definition.definition_scope(), name,)?
            .map(|binding| binding.id()),
        Some(definition.binding().id())
    );
    assert_ne!(definition.binding().id(), flet_definition.binding().id());

    assert!(matches!(builder.bindings_mut().bind_local_functions_issued(
        &root, LocalFunctionKind::Labels, &[name, name],
    ), Err(BindingError::DuplicateName { scope, symbol, namespace: BindingNamespace::Function })
        if scope == root.id() && symbol == name));
    assert_eq!(
        builder.bindings_mut().scope_handle(root.id())?.id(),
        root.id()
    );
    Ok(())
}

#[test]
fn issued_cfg_preserves_conditional_edges_and_exit_targets() -> Result<(), Box<dyn Error>> {
    let id = form(4);
    let mut builder = form_builder(id)?;
    let root = builder.root_scope_handle();
    let function = builder.alloc_node_issued(&root, NodeKind::Literal(Literal::True))?;
    let value = builder.alloc_node_issued(&root, NodeKind::Literal(Literal::Nil))?;
    let flow = builder
        .control_flow_mut()
        .begin_function_issued(&function)?;
    let entry = builder.control_flow_mut().create_block_issued(&flow)?;
    let yes = builder.control_flow_mut().create_block_issued(&flow)?;
    let no = builder.control_flow_mut().create_block_issued(&flow)?;
    let block_exit = builder.control_flow_mut().create_block_issued(&flow)?;
    let tag_exit = builder.control_flow_mut().create_block_issued(&flow)?;
    let dynamic_exit = builder.control_flow_mut().create_block_issued(&flow)?;
    builder.control_flow_mut().set_terminator_issued(
        &entry,
        IssuedTerminator::Conditional {
            condition: value.clone(),
            if_true: yes.clone(),
            if_false: no.clone(),
        },
    )?;
    builder.control_flow_mut().set_terminator_issued(
        &yes,
        IssuedTerminator::NonLocalExit {
            target: IssuedExitTarget::Function(function.clone()),
            values: vec![value.clone()],
            cleanups: Vec::new(),
        },
    )?;
    builder.control_flow_mut().set_terminator_issued(
        &no,
        IssuedTerminator::Return {
            values: vec![value.clone()],
        },
    )?;
    for (block, target) in [
        (&block_exit, IssuedExitTarget::Block(function.clone())),
        (&tag_exit, IssuedExitTarget::Tag(no.clone())),
        (&dynamic_exit, IssuedExitTarget::Dynamic(value.clone())),
    ] {
        builder.control_flow_mut().set_terminator_issued(
            block,
            IssuedTerminator::NonLocalExit {
                target,
                values: vec![value.clone()],
                cleanups: Vec::new(),
            },
        )?;
    }
    let form = builder.finish()?;
    assert_eq!(
        form.control_flow()
            .block(entry.id())
            .map(ncl_hir::BasicBlock::terminator),
        Some(&Terminator::Conditional {
            condition: value.id(),
            if_true: yes.id(),
            if_false: no.id()
        })
    );
    for (block, target) in [
        (&block_exit, ExitTarget::Block(function.id())),
        (&tag_exit, ExitTarget::Tag(no.id())),
        (&dynamic_exit, ExitTarget::Dynamic(value.id())),
    ] {
        assert_eq!(
            form.control_flow()
                .block(block.id())
                .map(ncl_hir::BasicBlock::terminator),
            Some(&Terminator::NonLocalExit {
                target,
                values: vec![value.id()],
                cleanups: Vec::new()
            })
        );
    }
    assert_eq!(
        form.control_flow()
            .block(yes.id())
            .map(ncl_hir::BasicBlock::terminator),
        Some(&Terminator::NonLocalExit {
            target: ExitTarget::Function(function.id()),
            values: vec![value.id()],
            cleanups: Vec::new()
        })
    );
    assert_eq!(
        form.control_flow()
            .block(no.id())
            .map(ncl_hir::BasicBlock::terminator),
        Some(&Terminator::Return {
            values: vec![value.id()]
        })
    );
    Ok(())
}
