//! Additional scope, ID, cleanup, and source-origin verifier cases.

use std::error::Error;

use super::control;
use super::node;
use super::node::MultipleValueOperation;
use super::source;
use super::{
    CleanupId, CompilationUnitId, FactAuthorization, FactCertainty, FactDomain, FactProvenance,
    FactRecord, Fixture, Node, NodeId, NodeKind, ScopeId, SourceOriginId, SymbolId,
    TypeSpecConstId, ValueId, VerifyError, conditional_cfg, form, return_cfg,
};

fn add_expansion_origin(
    fixture: &mut Fixture,
    transform_name: SymbolId,
) -> Result<SourceOriginId, Box<dyn Error>> {
    let mut files = source::SourceFiles::new(fixture.form.compilation_unit());
    let file = files.add("hir-test.lisp", "x")?;
    let span = files.span(file, 0, 1)?;
    let transform =
        source::SourceTransform::new(source::SourceTransformKind::MacroExpansion, transform_name);
    Ok(fixture
        .origins
        .add_expansion(&files, file, span, fixture.origin, transform)?)
}

fn add_let(
    fixture: &mut Fixture,
    kind: node::LetKind,
    bindings: Vec<node::LetBinding>,
    initializer_scopes: Vec<ScopeId>,
    binding_scopes: Vec<ScopeId>,
    body_scope: ScopeId,
) -> Result<NodeId, Box<dyn Error>> {
    Ok(fixture.add_node(
        fixture.root,
        NodeKind::Let {
            kind,
            bindings,
            initializer_scopes,
            binding_scopes,
            body_scope,
            body: Vec::new(),
        },
    )?)
}

#[path = "structural/bindings.rs"]
mod bindings;
#[path = "structural/cleanup.rs"]
mod cleanup;
#[path = "structural/control_flow.rs"]
mod control_flow;
#[path = "structural/facts.rs"]
mod facts;
#[path = "structural/graph.rs"]
mod graph;
#[path = "structural/identities.rs"]
mod identities;
#[path = "structural/source_origins.rs"]
mod source_origins;
