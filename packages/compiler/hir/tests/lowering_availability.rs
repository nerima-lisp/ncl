//! Tests for cached values crossing CFG boundaries during lowering.

use std::error::Error;

use ncl_hir::{
    CompilationUnitId, FormId, HirFormBuilder, Literal, NodeKind, SourceFiles, SourceOrigins,
    Terminator,
};

fn builder_for(
    compilation_unit: CompilationUnitId,
    form_id: FormId,
) -> Result<HirFormBuilder, Box<dyn Error>> {
    let mut files = SourceFiles::new(compilation_unit);
    let file = files.add("lowering-availability.lisp", "t")?;
    let span = files.span(file, 0, 1)?;
    let mut origins = SourceOrigins::new(form_id);
    let origin = origins.add_source(&files, file, span)?;
    Ok(HirFormBuilder::new(form_id, origins, origin)?)
}

#[test]
fn preheader_value_is_rejected_when_nested_cfg_is_unreachable() -> Result<(), Box<dyn Error>> {
    let compilation_unit = CompilationUnitId::new(0);
    let form_id = FormId::new(compilation_unit, 8);
    let mut files = SourceFiles::new(compilation_unit);
    let file = files.add("nested-control-flow.lisp", "t")?;
    let span = files.span(file, 0, 1)?;
    let mut origins = SourceOrigins::new(form_id);
    let origin = origins.add_source(&files, file, span)?;
    let mut builder = HirFormBuilder::new(form_id, origins, origin)?;
    let scope = builder.root_scope();
    let condition = builder.alloc_node(scope, NodeKind::Literal(Literal::True))?;
    let outer = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let inner = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    builder.add_root(condition)?;
    let flow = builder.control_flow_mut();
    flow.begin_function(outer)?;
    let outer_entry = flow.create_block(outer)?;
    let outer_unreachable = flow.create_block(outer)?;
    flow.set_terminator(outer_entry, Terminator::Return { values: Vec::new() })?;
    flow.append_operation(outer_unreachable, inner)?;
    flow.set_terminator(outer_unreachable, Terminator::Return { values: Vec::new() })?;

    flow.begin_function(inner)?;
    let inner_entry = flow.create_block(inner)?;
    let if_true = flow.create_block(inner)?;
    let if_false = flow.create_block(inner)?;
    flow.set_terminator(
        inner_entry,
        Terminator::Conditional {
            condition,
            if_true,
            if_false,
        },
    )?;
    flow.set_terminator(if_true, Terminator::Return { values: Vec::new() })?;
    flow.set_terminator(if_false, Terminator::Return { values: Vec::new() })?;
    builder.add_root(outer)?;

    let form = builder.finish()?;
    let symbols = ncl_hir::SymbolTable::new(compilation_unit);
    assert!(form.verify(&symbols).is_ok());
    assert!(matches!(
        ncl_hir::lower::lower(&form.verify(&symbols)?),
        Err(ncl_hir::lower::LowerError::NodeValueNotAvailableInBlock {
            node: actual_node,
            use_block: Some(actual_block),
            definition_block: None,
        }) if actual_node == condition && actual_block == inner_entry
    ));
    Ok(())
}

#[test]
fn dominating_outer_block_condition_lowers_in_nested_tagbody() -> Result<(), Box<dyn Error>> {
    let compilation_unit = CompilationUnitId::new(0);
    let form_id = FormId::new(compilation_unit, 9);
    let mut files = SourceFiles::new(compilation_unit);
    let file = files.add("nested-control-flow.lisp", "t")?;
    let span = files.span(file, 0, 1)?;
    let mut origins = SourceOrigins::new(form_id);
    let origin = origins.add_source(&files, file, span)?;
    let mut builder = HirFormBuilder::new(form_id, origins, origin)?;
    let scope = builder.root_scope();
    let condition = builder.alloc_node(scope, NodeKind::Literal(Literal::True))?;
    let outer = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let inner = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let flow = builder.control_flow_mut();
    flow.begin_function(outer)?;
    let outer_entry = flow.create_block(outer)?;
    flow.append_operation(outer_entry, condition)?;
    flow.append_operation(outer_entry, inner)?;
    flow.set_terminator(outer_entry, Terminator::Return { values: Vec::new() })?;

    flow.begin_function(inner)?;
    let inner_entry = flow.create_block(inner)?;
    let if_true = flow.create_block(inner)?;
    let if_false = flow.create_block(inner)?;
    flow.set_terminator(
        inner_entry,
        Terminator::Conditional {
            condition,
            if_true,
            if_false,
        },
    )?;
    flow.set_terminator(if_true, Terminator::Return { values: Vec::new() })?;
    flow.set_terminator(if_false, Terminator::Return { values: Vec::new() })?;
    builder.add_root(outer)?;

    let form = builder.finish()?;
    let symbols = ncl_hir::SymbolTable::new(compilation_unit);
    assert!(form.verify(&symbols).is_ok());
    let lowered = ncl_hir::lower::lower(&form.verify(&symbols)?)?;
    assert!(
        lowered
            .entry
            .blocks
            .iter()
            .any(|block| { matches!(&block.terminator, ncl_ir::Terminator::Branch { .. }) })
    );
    Ok(())
}

#[test]
fn cached_node_from_another_flow_is_rejected_after_context_pops() -> Result<(), Box<dyn Error>> {
    let compilation_unit = CompilationUnitId::new(0);
    let form_id = FormId::new(compilation_unit, 10);
    let mut builder = builder_for(compilation_unit, form_id)?;
    let scope = builder.root_scope();
    let value = builder.alloc_node(scope, NodeKind::Literal(Literal::True))?;
    let first = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let second = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let (first_block, second_block) = {
        let flow = builder.control_flow_mut();
        flow.begin_function(first)?;
        let first_block = flow.create_block(first)?;
        flow.append_operation(first_block, value)?;
        flow.set_terminator(first_block, Terminator::Return { values: Vec::new() })?;

        flow.begin_function(second)?;
        let second_block = flow.create_block(second)?;
        flow.append_operation(second_block, value)?;
        flow.set_terminator(second_block, Terminator::Return { values: Vec::new() })?;
        (first_block, second_block)
    };
    builder.add_root(first)?;
    builder.add_root(second)?;

    let form = builder.finish()?;
    let symbols = ncl_hir::SymbolTable::new(compilation_unit);
    let verified = form.verify(&symbols)?;
    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::NodeValueNotAvailableInBlock {
            node,
            use_block: Some(use_block),
            definition_block: Some(definition_block),
        }) if node == value
            && use_block == second_block
            && definition_block == first_block
    ));
    Ok(())
}

#[test]
fn outer_node_in_unreachable_parent_is_rejected_in_nested_flow() -> Result<(), Box<dyn Error>> {
    let compilation_unit = CompilationUnitId::new(0);
    let form_id = FormId::new(compilation_unit, 11);
    let mut builder = builder_for(compilation_unit, form_id)?;
    let scope = builder.root_scope();
    let condition = builder.alloc_node(scope, NodeKind::Literal(Literal::True))?;
    let outer = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let inner = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let (outer_unreachable, inner_entry) = {
        let flow = builder.control_flow_mut();
        flow.begin_function(outer)?;
        let outer_entry = flow.create_block(outer)?;
        let outer_unreachable = flow.create_block(outer)?;
        flow.set_terminator(outer_entry, Terminator::Return { values: Vec::new() })?;
        flow.append_operation(outer_unreachable, condition)?;
        flow.append_operation(outer_unreachable, inner)?;
        flow.set_terminator(outer_unreachable, Terminator::Return { values: Vec::new() })?;

        flow.begin_function(inner)?;
        let inner_entry = flow.create_block(inner)?;
        let if_true = flow.create_block(inner)?;
        let if_false = flow.create_block(inner)?;
        flow.set_terminator(
            inner_entry,
            Terminator::Conditional {
                condition,
                if_true,
                if_false,
            },
        )?;
        flow.set_terminator(if_true, Terminator::Return { values: Vec::new() })?;
        flow.set_terminator(if_false, Terminator::Return { values: Vec::new() })?;
        (outer_unreachable, inner_entry)
    };
    builder.add_root(outer)?;

    let form = builder.finish()?;
    let symbols = ncl_hir::SymbolTable::new(compilation_unit);
    let verified = form.verify(&symbols)?;
    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::NodeValueNotAvailableInBlock {
            node,
            use_block: Some(use_block),
            definition_block: Some(definition_block),
        }) if node == condition
            && use_block == inner_entry
            && definition_block == outer_unreachable
    ));
    Ok(())
}

#[test]
fn cfg_defined_node_is_rejected_as_a_root_after_context_pops() -> Result<(), Box<dyn Error>> {
    let compilation_unit = CompilationUnitId::new(0);
    let form_id = FormId::new(compilation_unit, 12);
    let mut builder = builder_for(compilation_unit, form_id)?;
    let scope = builder.root_scope();
    let value = builder.alloc_node(scope, NodeKind::Literal(Literal::True))?;
    let tagbody = builder.alloc_node(
        scope,
        NodeKind::Tagbody {
            tags: Vec::new(),
            forms: Vec::new(),
        },
    )?;
    let block = {
        let flow = builder.control_flow_mut();
        flow.begin_function(tagbody)?;
        let block = flow.create_block(tagbody)?;
        flow.append_operation(block, value)?;
        flow.set_terminator(block, Terminator::Return { values: Vec::new() })?;
        block
    };
    builder.add_root(tagbody)?;
    builder.add_root(value)?;

    let form = builder.finish()?;
    let symbols = ncl_hir::SymbolTable::new(compilation_unit);
    let verified = form.verify(&symbols)?;
    assert!(matches!(
        ncl_hir::lower::lower(&verified),
        Err(ncl_hir::lower::LowerError::NodeValueNotAvailableInBlock {
            node,
            use_block: None,
            definition_block: Some(definition_block),
        }) if node == value && definition_block == block
    ));
    Ok(())
}
