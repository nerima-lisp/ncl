use std::collections::{HashMap, HashSet};

use ncl_hir::binding::ScopeHandle;
use ncl_hir::{
    FormId, HirForm, HirFormBuilder, OptimizationPolicy, ScopeId, SourceOriginId, SourceOrigins,
    SymbolId, SymbolTable,
};

use crate::symbols::SymbolRef;

use super::HirBuildError;

/// Reconstructs the slot of an ID returned by this append-only builder.
#[inline]
const fn issued_index_to_usize(index: u32) -> usize {
    #[cfg(target_pointer_width = "16")]
    {
        let [low, high, _, _] = index.to_le_bytes();
        usize::from(u16::from_le_bytes([low, high]))
    }
    #[cfg(target_pointer_width = "32")]
    {
        usize::from_le_bytes(index.to_le_bytes())
    }
    #[cfg(target_pointer_width = "64")]
    {
        let [first, second, third, fourth] = index.to_le_bytes();
        usize::from_le_bytes([first, second, third, fourth, 0, 0, 0, 0])
    }
}

#[derive(Clone, Copy)]
pub(super) struct TagTarget {
    pub(super) block: ncl_hir::BlockId,
    pub(super) cleanup_depth: usize,
    pub(super) function_depth: usize,
    pub(super) owner: ncl_hir::NodeId,
}

pub(super) struct BuildContext<'a> {
    pub(super) form: HirFormBuilder,
    pub(super) symbols: &'a mut SymbolTable,
    pub(super) form_id: FormId,
    pub(super) specials: HashMap<ScopeId, HashSet<SymbolId>>,
    pub(super) block_targets: Vec<HashMap<SymbolId, (ncl_hir::NodeId, usize)>>,
    pub(super) tag_targets: Vec<HashMap<SymbolId, TagTarget>>,
    pub(super) tagbody_owners: Vec<ncl_hir::NodeId>,
    pub(super) function_depth: usize,
    pub(super) policies: Vec<OptimizationPolicy>,
    pub(super) cleanups: Vec<ncl_hir::CleanupId>,
    pub(super) next_cleanup: usize,
    pub(super) root_scope: ScopeHandle,
    pub(super) issued_nodes: Vec<ncl_hir::control::IssuedNode>,
    pub(super) issued_blocks: Vec<ncl_hir::control::IssuedBlock>,
}

impl<'a> BuildContext<'a> {
    pub(super) fn new(
        form: FormId,
        origins: SourceOrigins,
        default_origin: SourceOriginId,
        symbols: &'a mut SymbolTable,
    ) -> Result<Self, HirBuildError> {
        let form_builder = HirFormBuilder::new(form, origins, default_origin)?;
        let root_scope_handle = form_builder.root_scope_handle();
        Ok(Self {
            form: form_builder,
            symbols,
            form_id: form,
            specials: HashMap::new(),
            block_targets: vec![HashMap::new()],
            tag_targets: vec![HashMap::new()],
            tagbody_owners: Vec::new(),
            function_depth: 0,
            policies: vec![OptimizationPolicy::default()],
            cleanups: Vec::new(),
            next_cleanup: 0,
            root_scope: root_scope_handle,
            issued_nodes: Vec::new(),
            issued_blocks: Vec::new(),
        })
    }

    pub(super) fn push_scope(
        &mut self,
        parent: &ScopeHandle,
    ) -> Result<ScopeHandle, HirBuildError> {
        self.form
            .bindings_mut()
            .push_scope_issued(parent)
            .map_err(HirBuildError::Binding)
    }

    pub(super) fn bind_variable(
        &mut self,
        scope: &ScopeHandle,
        symbol: SymbolId,
    ) -> Result<ncl_hir::BindingId, HirBuildError> {
        let binding = self
            .form
            .bindings_mut()
            .bind_variable_issued(scope, symbol)?;
        Ok(binding.id())
    }

    pub(super) fn bind_local_functions(
        &mut self,
        parent: &ScopeHandle,
        kind: ncl_hir::LocalFunctionKind,
        names: &[SymbolId],
    ) -> Result<ncl_hir::binding::IssuedLocalFunctionGroup, HirBuildError> {
        let group = self
            .form
            .bindings_mut()
            .bind_local_functions_issued(parent, kind, names)?;
        Ok(group)
    }

    pub(super) fn issued_node(&self, node: ncl_hir::NodeId) -> &ncl_hir::control::IssuedNode {
        let index = issued_index_to_usize(node.index());
        #[expect(
            clippy::indexing_slicing,
            reason = "front lowering only passes node IDs returned by this append-only builder"
        )]
        // check-added-lines: allow(index) front node IDs retain their same-builder append slots
        &self.issued_nodes[index]
    }

    pub(super) fn issued_block(&self, block: ncl_hir::BlockId) -> &ncl_hir::control::IssuedBlock {
        let index = issued_index_to_usize(block.index());
        #[expect(
            clippy::indexing_slicing,
            reason = "front lowering only passes block IDs returned by this append-only builder"
        )]
        // check-added-lines: allow(index) front block IDs retain their same-builder append slots
        &self.issued_blocks[index]
    }

    pub(super) fn intern(&mut self, symbol: &SymbolRef) -> Result<SymbolId, HirBuildError> {
        let id = self.symbols.intern(
            self.form_id,
            symbol.package.as_deref(),
            &symbol.name,
            symbol.uninterned,
        )?;
        self.form.register_symbol(id)?;
        Ok(id)
    }

    pub(super) fn special(
        &mut self,
        scope: &ScopeHandle,
        symbol: SymbolId,
    ) -> Result<bool, HirBuildError> {
        let binding_scope = {
            let bindings = self.form.bindings_mut();
            bindings
                .resolve_variable_issued(scope, symbol)?
                .map(|binding| {
                    bindings
                        .binding_issued(&binding)
                        .map(ncl_hir::Binding::scope)
                })
                .transpose()?
        };
        let mut current = Some(scope.clone());
        while let Some(candidate) = current {
            let candidate_id = candidate.id();
            if self
                .specials
                .get(&candidate_id)
                .is_some_and(|symbols| symbols.contains(&symbol))
            {
                return Ok(true);
            }
            // A local declaration wins above; otherwise this binding shadows outer declarations.
            if binding_scope == Some(candidate_id) {
                return Ok(false);
            }
            current = self.form.bindings_mut().scope_parent_issued(&candidate)?;
        }
        Ok(false)
    }

    pub(super) fn resolved_variable(
        &mut self,
        scope: &ScopeHandle,
        symbol: &SymbolRef,
    ) -> Result<
        (
            ncl_hir::VariableTarget,
            Option<ncl_hir::binding::BindingHandle>,
        ),
        HirBuildError,
    > {
        let symbol_id = self.intern(symbol)?;
        if self.special(scope, symbol_id)? {
            return Ok((ncl_hir::VariableTarget::Special(symbol_id), None));
        }
        if let Some(binding) = self
            .form
            .bindings_mut()
            .resolve_variable_issued(scope, symbol_id)?
        {
            let id = binding.id();
            return Ok((ncl_hir::VariableTarget::Lexical(id), Some(binding)));
        }
        Ok((ncl_hir::VariableTarget::Global(symbol_id), None))
    }

    pub(super) fn push_scope_maps(&mut self) {
        self.block_targets.push(HashMap::new());
        self.tag_targets.push(HashMap::new());
        self.policies
            .push(self.policies.last().copied().unwrap_or_default());
    }

    pub(super) fn pop_scope_maps(&mut self) {
        self.block_targets.pop();
        self.tag_targets.pop();
        if self.policies.len() > 1 {
            self.policies.pop();
        }
    }

    pub(super) const fn enter_function(&mut self) {
        self.function_depth += 1;
    }

    pub(super) const fn leave_function(&mut self) {
        self.function_depth -= 1;
    }

    pub(super) fn add_special(&mut self, scope: &ScopeHandle, symbol: SymbolId) {
        let _ = self.specials.entry(scope.id()).or_default().insert(symbol);
    }

    pub(super) fn add_block_target(&mut self, symbol: SymbolId, node: ncl_hir::NodeId) {
        if let Some(scope) = self.block_targets.last_mut() {
            let _ = scope.insert(symbol, (node, self.cleanups.len()));
        }
    }

    pub(super) fn find_block_target(&self, symbol: SymbolId) -> Option<(ncl_hir::NodeId, usize)> {
        self.block_targets
            .iter()
            .rev()
            .find_map(|scope| scope.get(&symbol).copied())
    }

    pub(super) fn add_tag_target(
        &mut self,
        symbol: SymbolId,
        block: ncl_hir::BlockId,
        owner: ncl_hir::NodeId,
    ) {
        if let Some(scope) = self.tag_targets.last_mut() {
            let _ = scope.insert(
                symbol,
                TagTarget {
                    block,
                    cleanup_depth: self.cleanups.len(),
                    function_depth: self.function_depth,
                    owner,
                },
            );
        }
    }

    pub(super) fn find_tag_target(&self, symbol: SymbolId) -> Option<TagTarget> {
        self.tag_targets
            .iter()
            .rev()
            .find_map(|scope| scope.get(&symbol).copied())
    }

    pub(super) fn has_current_tag_target(&self, symbol: SymbolId) -> bool {
        self.tag_targets
            .last()
            .is_some_and(|scope| scope.contains_key(&symbol))
    }

    pub(super) fn finish(self) -> Result<HirForm, HirBuildError> {
        self.form.finish().map_err(HirBuildError::Form)
    }
}
