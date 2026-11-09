use std::collections::HashMap;
use std::sync::Arc;

use super::{
    Binding, BindingEnvironment, BindingError, BindingKind, BindingNamespace, BindingUseKind,
    LocalFunctionKind, ScopeId, check_append_capacity,
};
use crate::control::IssuedNode;
use crate::ids::{BindingId, FormId, IdError, SymbolId};

#[derive(Clone, Debug)]
pub(super) struct ScopeFrame {
    pub(super) id: ScopeId,
    pub(super) parent: Option<ScopeLocation>,
    pub(super) variables: HashMap<SymbolId, BindingLocation>,
    pub(super) functions: HashMap<SymbolId, BindingLocation>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ScopeLocation {
    pub(super) id: ScopeId,
    pub(super) slot: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BindingLocation {
    pub(super) id: BindingId,
    pub(super) slot: usize,
}

/// An opaque binding identity issued by one binding environment.
#[derive(Clone)]
pub struct BindingHandle {
    id: BindingId,
    slot: usize,
    owner: Arc<()>,
}

impl std::fmt::Debug for BindingHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BindingHandle")
            .field("id", &self.id)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl BindingHandle {
    /// Returns the binding identity represented by this handle.
    #[must_use]
    pub const fn id(&self) -> BindingId {
        self.id
    }
}

/// An opaque scope identity issued by one binding environment.
#[derive(Clone)]
pub struct ScopeHandle {
    id: ScopeId,
    slot: usize,
    owner: Arc<()>,
}

impl std::fmt::Debug for ScopeHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ScopeHandle")
            .field("id", &self.id)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

/// A local-function definition whose identities were issued by one environment.
#[derive(Clone, Debug)]
pub struct IssuedLocalFunctionBinding {
    symbol: SymbolId,
    binding: BindingHandle,
    definition_scope: ScopeHandle,
}

impl IssuedLocalFunctionBinding {
    /// Returns the interned function name.
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Returns the issued binding identity.
    #[must_use]
    pub const fn binding(&self) -> &BindingHandle {
        &self.binding
    }

    /// Returns the issued scope visible while compiling the definition.
    #[must_use]
    pub const fn definition_scope(&self) -> &ScopeHandle {
        &self.definition_scope
    }
}

/// A local-function group carrying handles for every issued identity.
#[derive(Clone, Debug)]
pub struct IssuedLocalFunctionGroup {
    body_scope: ScopeHandle,
    definitions: Vec<IssuedLocalFunctionBinding>,
}

impl IssuedLocalFunctionGroup {
    /// Returns the issued body scope.
    #[must_use]
    pub const fn body_scope(&self) -> &ScopeHandle {
        &self.body_scope
    }

    /// Returns definitions in source order.
    #[must_use]
    pub fn definitions(&self) -> &[IssuedLocalFunctionBinding] {
        &self.definitions
    }
}

impl ScopeHandle {
    /// Returns the HIR identity represented by this handle.
    #[must_use]
    pub const fn id(&self) -> ScopeId {
        self.id
    }
}

impl BindingEnvironment {
    pub(super) fn push_scope_validated(
        &mut self,
        parent: ScopeLocation,
    ) -> Result<ScopeLocation, BindingError> {
        let slot = self.scopes.len();
        let index = u32::try_from(slot).map_err(|_| IdError::IndexOverflow { index: slot })?;
        let id = ScopeId {
            form: self.form,
            index,
        };
        self.scopes.push(ScopeFrame {
            id,
            parent: Some(parent),
            variables: HashMap::new(),
            functions: HashMap::new(),
        });
        Ok(ScopeLocation { id, slot })
    }

    pub(super) fn insert_issued(
        &mut self,
        scope: ScopeLocation,
        symbol: SymbolId,
        kind: BindingKind,
        namespace: BindingNamespace,
    ) -> Result<BindingLocation, BindingError> {
        let frame = self.scope_frame_issued(scope);
        let exists = match namespace {
            BindingNamespace::Variable => frame.variables.contains_key(&symbol),
            BindingNamespace::Function => frame.functions.contains_key(&symbol),
        };
        if exists {
            return Err(BindingError::DuplicateName {
                scope: scope.id,
                symbol,
                namespace,
            });
        }
        check_append_capacity(self.bindings.len(), 1)?;
        let slot = self.bindings.len();
        let id = BindingId::try_from_index(self.form, slot)?;
        let allocated = self.bindings.allocate(Binding {
            id,
            symbol,
            kind,
            scope: scope.id,
            reads: Vec::new(),
            writes: Vec::new(),
        })?;
        let location = BindingLocation {
            id: allocated,
            slot,
        };
        let frame = self.scope_frame_mut_issued(scope);
        match namespace {
            BindingNamespace::Variable => frame.variables.insert(symbol, location),
            BindingNamespace::Function => frame.functions.insert(symbol, location),
        };
        Ok(location)
    }

    pub(super) fn resolve(
        &self,
        scope: ScopeId,
        symbol: SymbolId,
        namespace: BindingNamespace,
    ) -> Result<Option<BindingId>, BindingError> {
        let scope = self.scope_frame(scope)?;
        Ok(self
            .resolve_issued(scope, symbol, namespace)
            .map(|binding| binding.id))
    }

    fn resolve_issued(
        &self,
        mut scope: ScopeLocation,
        symbol: SymbolId,
        namespace: BindingNamespace,
    ) -> Option<BindingLocation> {
        loop {
            let frame = self.scope_frame_issued(scope);
            let binding = match namespace {
                BindingNamespace::Variable => frame.variables.get(&symbol),
                BindingNamespace::Function => frame.functions.get(&symbol),
            };
            if let Some(binding) = binding {
                return Some(*binding);
            }
            scope = frame.parent?;
        }
    }

    pub(super) fn scope_frame(&self, scope: ScopeId) -> Result<ScopeLocation, BindingError> {
        if scope.form != self.form {
            return Err(BindingError::UnknownScope(scope));
        }
        let slot = usize::try_from(scope.index).map_err(|_| BindingError::UnknownScope(scope))?;
        self.scopes
            .get(slot)
            .filter(|frame| frame.id == scope)
            .ok_or(BindingError::UnknownScope(scope))?;
        Ok(ScopeLocation { id: scope, slot })
    }

    pub(crate) fn new_with_node_owner(form: FormId, node_owner: Arc<()>) -> Self {
        let root = ScopeId { form, index: 0 };
        Self {
            form,
            bindings: super::BindingArena::new(form),
            scopes: vec![ScopeFrame {
                id: root,
                parent: None,
                variables: HashMap::default(),
                functions: HashMap::default(),
            }],
            root,
            handle_owner: Arc::new(()),
            node_owner,
        }
    }

    /// Returns an opaque handle for the root scope.
    #[must_use]
    pub fn root_scope_handle(&self) -> ScopeHandle {
        self.issue_scope_handle(ScopeLocation {
            id: self.root,
            slot: 0,
        })
    }

    /// Creates a handle after validating a caller-supplied scope identity.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` when `id` is not in this environment.
    pub fn scope_handle(&self, id: ScopeId) -> Result<ScopeHandle, BindingError> {
        let scope = self.scope_frame(id)?;
        Ok(self.issue_scope_handle(scope))
    }

    /// Returns the parent of a scope handle from this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` for a foreign or invalid handle.
    pub fn scope_parent_issued(
        &self,
        scope: &ScopeHandle,
    ) -> Result<Option<ScopeHandle>, BindingError> {
        let scope = self.handle_scope_location(scope)?;
        Ok(self
            .scope_frame_issued(scope)
            .parent
            .map(|parent| self.issue_scope_handle(parent)))
    }

    /// Creates a child under a scope handle from this environment.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope` for a foreign handle or `Id` if the scope index is exhausted.
    pub fn push_scope_issued(&mut self, parent: &ScopeHandle) -> Result<ScopeHandle, BindingError> {
        let parent = self.handle_scope_location(parent)?;
        self.push_scope_validated(parent)
            .map(|id| self.issue_scope_handle(id))
    }

    /// Binds in a scope handle from this environment; duplicates and ID overflow remain checked.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope`, `DuplicateName`, or `Id` when scope, name, or ID validation fails.
    pub fn bind_variable_issued(
        &mut self,
        scope: &ScopeHandle,
        symbol: SymbolId,
    ) -> Result<BindingHandle, BindingError> {
        let scope = self.handle_scope_location(scope)?;
        let binding = self.insert_issued(
            scope,
            symbol,
            BindingKind::LexicalVariable,
            BindingNamespace::Variable,
        )?;
        Ok(self.binding_handle(binding))
    }

    /// Creates a local-function group under a scope handle from this environment.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope`, `DuplicateName`, or `Id` when validation or allocation fails.
    pub fn bind_local_functions_issued(
        &mut self,
        parent: &ScopeHandle,
        kind: LocalFunctionKind,
        names: &[SymbolId],
    ) -> Result<IssuedLocalFunctionGroup, BindingError> {
        let parent = self.handle_scope_location(parent)?;
        let mut seen = std::collections::HashSet::with_capacity(names.len());
        for symbol in names {
            if !seen.insert(*symbol) {
                return Err(BindingError::DuplicateName {
                    scope: parent.id,
                    symbol: *symbol,
                    namespace: BindingNamespace::Function,
                });
            }
        }
        check_append_capacity(self.scopes.len(), 1)?;
        check_append_capacity(self.bindings.len(), names.len())?;
        let body_scope = self.push_scope_validated(parent)?;
        let mut definitions = Vec::with_capacity(names.len());
        for symbol in names {
            let binding = self.insert_issued(
                body_scope,
                *symbol,
                BindingKind::LocalFunction,
                BindingNamespace::Function,
            )?;
            let definition_scope = match kind {
                LocalFunctionKind::Flet => parent,
                LocalFunctionKind::Labels => body_scope,
            };
            definitions.push(IssuedLocalFunctionBinding {
                symbol: *symbol,
                binding: self.binding_handle(binding),
                definition_scope: self.issue_scope_handle(definition_scope),
            });
        }
        Ok(IssuedLocalFunctionGroup {
            body_scope: self.issue_scope_handle(body_scope),
            definitions,
        })
    }

    /// Resolves a variable name from a scope handle issued by this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` for a foreign or invalid scope handle.
    pub fn resolve_variable_issued(
        &self,
        scope: &ScopeHandle,
        symbol: SymbolId,
    ) -> Result<Option<BindingHandle>, BindingError> {
        let scope = self.handle_scope_location(scope)?;
        Ok(self
            .resolve_issued(scope, symbol, BindingNamespace::Variable)
            .map(|binding| self.binding_handle(binding)))
    }

    /// Resolves a function name from a scope handle issued by this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` for a foreign or invalid scope handle.
    pub fn resolve_function_issued(
        &self,
        scope: &ScopeHandle,
        symbol: SymbolId,
    ) -> Result<Option<BindingHandle>, BindingError> {
        let scope = self.handle_scope_location(scope)?;
        Ok(self
            .resolve_issued(scope, symbol, BindingNamespace::Function)
            .map(|binding| self.binding_handle(binding)))
    }

    /// Returns a binding handle issued by this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownBinding` for a foreign or invalid binding handle.
    pub fn binding_issued(&self, binding: &BindingHandle) -> Result<&Binding, BindingError> {
        if !Arc::ptr_eq(&binding.owner, &self.handle_owner) {
            return Err(BindingError::UnknownBinding(binding.id));
        }
        Ok(self.bindings.get_by_validated_slot(binding.slot))
    }

    /// Records a use through issued binding and node handles.
    ///
    /// # Errors
    ///
    /// Returns `UnknownBinding` or `ForeignUse` when either handle is invalid or foreign.
    pub fn record_use_issued(
        &mut self,
        binding: &BindingHandle,
        node: &IssuedNode,
        kind: BindingUseKind,
    ) -> Result<(), BindingError> {
        if !Arc::ptr_eq(&binding.owner, &self.handle_owner) {
            return Err(BindingError::UnknownBinding(binding.id));
        }
        if !node.belongs_to(&self.node_owner) {
            return Err(BindingError::ForeignUse(node.id()));
        }
        let binding = self.bindings.get_mut_by_validated_slot(binding.slot);
        match kind {
            BindingUseKind::Read => binding.reads.push(node.id()),
            BindingUseKind::Write => binding.writes.push(node.id()),
        }
        Ok(())
    }

    pub(crate) fn handle_scope_id(&self, scope: &ScopeHandle) -> Result<ScopeId, BindingError> {
        self.handle_scope_location(scope).map(|scope| scope.id)
    }

    fn handle_scope_location(&self, scope: &ScopeHandle) -> Result<ScopeLocation, BindingError> {
        if Arc::ptr_eq(&scope.owner, &self.handle_owner) {
            Ok(ScopeLocation {
                id: scope.id,
                slot: scope.slot,
            })
        } else {
            Err(BindingError::UnknownScope(scope.id))
        }
    }

    fn issue_scope_handle(&self, scope: ScopeLocation) -> ScopeHandle {
        ScopeHandle {
            id: scope.id,
            slot: scope.slot,
            owner: Arc::clone(&self.handle_owner),
        }
    }

    fn binding_handle(&self, binding: BindingLocation) -> BindingHandle {
        BindingHandle {
            id: binding.id,
            slot: binding.slot,
            owner: Arc::clone(&self.handle_owner),
        }
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "scope locations come from validated IDs or same-environment handles"
    )]
    pub(super) fn scope_frame_issued(&self, scope: ScopeLocation) -> &ScopeFrame {
        // check-added-lines: allow(index) validated scope locations retain their append-only slots
        &self.scopes[scope.slot]
    }

    #[expect(
        clippy::indexing_slicing,
        reason = "scope locations come from validated IDs or same-environment handles"
    )]
    pub(super) fn scope_frame_mut_issued(&mut self, scope: ScopeLocation) -> &mut ScopeFrame {
        // check-added-lines: allow(index) validated scope locations retain their append-only slots
        &mut self.scopes[scope.slot]
    }
}
