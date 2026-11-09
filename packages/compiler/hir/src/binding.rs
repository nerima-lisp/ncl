//! Lexical variable and local-function identity with explicit scope visibility.

use std::collections::HashSet;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::sync::Arc;

use crate::arena::{Arena, validated_index_to_usize};
use crate::ids::{BindingId, FormId, IdError, NodeId, SymbolId};

#[path = "binding/issued.rs"]
mod issued;
pub use issued::{
    BindingHandle, IssuedLocalFunctionBinding, IssuedLocalFunctionGroup, ScopeHandle,
};
use issued::{ScopeFrame, ScopeLocation};

/// Storage for bindings in one top-level form.
pub type BindingArena = Arena<Binding, BindingId>;

/// The kind of local function scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LocalFunctionKind {
    /// Function definitions do not see their own local group.
    Flet,
    /// Function definitions see every function in their local group.
    Labels,
}

/// A variable or local-function binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    id: BindingId,
    symbol: SymbolId,
    kind: BindingKind,
    scope: ScopeId,
    reads: Vec<NodeId>,
    writes: Vec<NodeId>,
}

impl Binding {
    /// Returns this binding's typed identity.
    #[must_use]
    pub const fn id(&self) -> BindingId {
        self.id
    }

    /// Returns the interned name of this binding.
    #[must_use]
    pub const fn symbol(&self) -> SymbolId {
        self.symbol
    }

    /// Returns whether this is a lexical variable or local function binding.
    #[must_use]
    pub const fn kind(&self) -> BindingKind {
        self.kind
    }

    /// Returns the lexical scope that owns this binding.
    #[must_use]
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }

    /// Returns the reference nodes that read this binding.
    #[must_use]
    pub fn reads(&self) -> &[NodeId] {
        &self.reads
    }

    /// Returns the assignment nodes that write this binding.
    #[must_use]
    pub fn writes(&self) -> &[NodeId] {
        &self.writes
    }
}

/// A binding's variable or function identity class.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BindingKind {
    /// A lexical variable.
    LexicalVariable,
    /// A lexical function introduced by FLET or LABELS.
    LocalFunction,
}

/// A namespace used while resolving names.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum BindingNamespace {
    /// Names in this namespace resolve to lexical variable bindings.
    Variable,
    /// Names in this namespace resolve to lexical function bindings.
    Function,
}

/// A lexical scope identity within one binding environment.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ScopeId {
    form: FormId,
    index: u32,
}

impl ScopeId {
    /// Returns the top-level form that owns this scope.
    #[must_use]
    pub const fn form(self) -> FormId {
        self.form
    }

    /// Returns this scope's position in the environment.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }
}

/// A local function binding and the scope used to compile its body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalFunctionBinding {
    /// The interned function name.
    pub symbol: SymbolId,
    /// The unique lexical function identity.
    pub binding: BindingId,
    /// The scope visible while compiling this function body.
    pub definition_scope: ScopeId,
}

/// A local function group's body scope and per-definition visibility.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalFunctionGroup {
    /// The scope where every local function name is visible.
    pub body_scope: ScopeId,
    /// The local definitions and their definition-body scopes.
    pub definitions: Vec<LocalFunctionBinding>,
}

/// Errors from scope or binding construction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BindingError {
    /// An ID index exceeded the supported `u32` range.
    Id(IdError),
    /// A scope is not owned by this environment or does not exist.
    UnknownScope(ScopeId),
    /// A binding identity is not present in this environment.
    UnknownBinding(BindingId),
    /// A name is already bound in the same scope and namespace.
    DuplicateName {
        /// The scope containing the first binding.
        scope: ScopeId,
        /// The duplicate symbol identity.
        symbol: SymbolId,
        /// The conflicting namespace.
        namespace: BindingNamespace,
    },
    /// A usage node belongs to a different top-level form.
    ForeignUse(NodeId),
}

impl Display for BindingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "binding error: {self:?}")
    }
}

impl Error for BindingError {}

impl From<IdError> for BindingError {
    fn from(error: IdError) -> Self {
        Self::Id(error)
    }
}

/// A form-local lexical environment and binding table.
#[derive(Debug)]
pub struct BindingEnvironment {
    form: FormId,
    bindings: BindingArena,
    scopes: Vec<ScopeFrame>,
    root: ScopeId,
    handle_owner: Arc<()>,
    node_owner: Arc<()>,
}

impl BindingEnvironment {
    /// Creates an environment with one empty root scope.
    #[must_use]
    pub fn new(form: FormId) -> Self {
        Self::new_with_node_owner(form, Arc::new(()))
    }

    /// Returns the scope used to resolve top-level lexical bindings.
    #[must_use]
    pub const fn root_scope(&self) -> ScopeId {
        self.root
    }

    /// Returns a scope's parent, rejecting a scope outside this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` when the scope is foreign or invalid.
    pub fn scope_parent(&self, scope: ScopeId) -> Result<Option<ScopeId>, BindingError> {
        let scope = self.scope_frame(scope)?;
        Ok(self
            .scope_frame_issued(scope)
            .parent
            .map(|parent| parent.id))
    }

    pub(crate) fn scope_parent_by_validated_id(&self, scope: ScopeId) -> Option<ScopeId> {
        let location = ScopeLocation {
            id: scope,
            slot: validated_index_to_usize(scope.index),
        };
        self.scope_frame_issued(location)
            .parent
            .map(|parent| parent.id)
    }

    /// Creates a child scope; rejects an invalid parent or exhausted scope index.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope` for an invalid parent or `Id` when the scope index is exhausted.
    pub fn push_scope(&mut self, parent: ScopeId) -> Result<ScopeId, BindingError> {
        let parent = self.scope_frame(parent)?;
        self.push_scope_validated(parent).map(|scope| scope.id)
    }

    /// Adds a lexical variable; rejects an invalid scope, duplicate name, or exhausted ID space.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope`, `DuplicateName`, or `Id` when scope, name, or ID validation fails.
    pub fn bind_variable(
        &mut self,
        scope: ScopeId,
        symbol: SymbolId,
    ) -> Result<BindingId, BindingError> {
        let scope = self.scope_frame(scope)?;
        self.insert_issued(
            scope,
            symbol,
            BindingKind::LexicalVariable,
            BindingNamespace::Variable,
        )
        .map(|binding| binding.id)
    }

    /// Adds a local function; rejects an invalid scope, duplicate name, or exhausted ID space.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope`, `DuplicateName`, or `Id` when scope, name, or ID validation fails.
    pub fn bind_function(
        &mut self,
        scope: ScopeId,
        symbol: SymbolId,
    ) -> Result<BindingId, BindingError> {
        let scope = self.scope_frame(scope)?;
        self.insert_issued(
            scope,
            symbol,
            BindingKind::LocalFunction,
            BindingNamespace::Function,
        )
        .map(|binding| binding.id)
    }

    /// Creates a FLET or LABELS group; duplicate names are rejected before mutation.
    ///
    /// # Errors
    ///
    /// Returns `UnknownScope`, `DuplicateName`, or `Id` when scope, name, or ID validation fails.
    pub fn bind_local_functions(
        &mut self,
        parent: ScopeId,
        kind: LocalFunctionKind,
        names: &[SymbolId],
    ) -> Result<LocalFunctionGroup, BindingError> {
        let parent = self.scope_frame(parent)?;
        let mut seen = HashSet::with_capacity(names.len());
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
            definitions.push(LocalFunctionBinding {
                symbol: *symbol,
                binding: binding.id,
                definition_scope: definition_scope.id,
            });
        }
        Ok(LocalFunctionGroup {
            body_scope: body_scope.id,
            definitions,
        })
    }

    /// Resolves the nearest lexical variable; rejects a scope outside this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` when `scope` is foreign or invalid.
    pub fn resolve_variable(
        &self,
        scope: ScopeId,
        symbol: SymbolId,
    ) -> Result<Option<BindingId>, BindingError> {
        self.resolve(scope, symbol, BindingNamespace::Variable)
    }

    /// Resolves the nearest local function; rejects a scope outside this environment.
    ///
    /// # Errors
    ///
    /// Returns `BindingError::UnknownScope` when `scope` is foreign or invalid.
    pub fn resolve_function(
        &self,
        scope: ScopeId,
        symbol: SymbolId,
    ) -> Result<Option<BindingId>, BindingError> {
        self.resolve(scope, symbol, BindingNamespace::Function)
    }

    /// Returns a binding when its identity belongs to this environment.
    #[must_use]
    pub fn binding(&self, id: BindingId) -> Option<&Binding> {
        self.bindings.get(id)
    }

    pub(crate) fn binding_by_validated_id(&self, id: BindingId) -> &Binding {
        self.bindings
            .get_by_validated_slot(validated_index_to_usize(id.index()))
    }

    /// Iterates over bindings in allocation order.
    pub fn iter(&self) -> impl Iterator<Item = &Binding> {
        self.bindings.iter().map(|(_, binding)| binding)
    }

    /// Records a read or write; rejects an invalid binding or foreign node.
    ///
    /// # Errors
    ///
    /// Returns `UnknownBinding` or `ForeignUse` when the binding is invalid or the node is foreign.
    pub fn record_use(
        &mut self,
        id: BindingId,
        node: NodeId,
        kind: BindingUseKind,
    ) -> Result<(), BindingError> {
        if node.form() != self.form {
            return Err(BindingError::ForeignUse(node));
        }
        let binding = self
            .bindings
            .get_mut(id)
            .ok_or(BindingError::UnknownBinding(id))?;
        match kind {
            BindingUseKind::Read => binding.reads.push(node),
            BindingUseKind::Write => binding.writes.push(node),
        }
        Ok(())
    }
}

/// Whether a reference node reads or assigns a binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BindingUseKind {
    /// A reference operation observes the binding's current value.
    Read,
    /// A store operation changes the value associated with the binding.
    Write,
}

fn check_append_capacity(current: usize, additional: usize) -> Result<(), BindingError> {
    if additional == 0 {
        return Ok(());
    }
    let last = current
        .checked_add(additional)
        .and_then(|end| end.checked_sub(1))
        .ok_or(IdError::IndexOverflow { index: usize::MAX })?;
    u32::try_from(last).map_err(|_| IdError::IndexOverflow { index: last })?;
    Ok(())
}
