use std::sync::Arc;

use crate::binding::{BindingHandle, ScopeHandle, ScopeId};
use crate::control::IssuedNode;
use crate::node::{Node, NodeKind};

use super::super::build_validation::BuilderValidation;
use super::super::error::FormError;
use super::super::metadata::{HirDeclaration, LambdaSignature, LambdaSignatureKey, ScopeMetadata};
use super::HirFormBuilder;

impl HirFormBuilder {
    /// Returns an opaque handle for the root scope.
    #[must_use]
    pub fn root_scope_handle(&self) -> ScopeHandle {
        self.bindings.root_scope_handle()
    }

    /// Retains metadata for a scope handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `FormError` when the scope is foreign or metadata references an invalid
    /// type, type-specifier constant, or symbol.
    pub fn set_scope_metadata_issued(
        &mut self,
        scope: &ScopeHandle,
        metadata: ScopeMetadata,
    ) -> Result<(), FormError> {
        let id = scope.id();
        let scope = self
            .bindings
            .handle_scope_id(scope)
            .map_err(|_| FormError::ForeignScope(id))?;
        self.set_scope_metadata_validated(scope, metadata)
    }

    pub(super) fn set_scope_metadata_validated(
        &mut self,
        scope: ScopeId,
        metadata: ScopeMetadata,
    ) -> Result<(), FormError> {
        for declaration in &metadata.declarations {
            match declaration {
                HirDeclaration::Type {
                    type_id,
                    source_specifier,
                    ..
                }
                | HirDeclaration::Ftype {
                    type_id,
                    source_specifier,
                    ..
                } => {
                    self.validate_type(*type_id)?;
                    self.validate_type_spec_constant(*source_specifier)?;
                }
                HirDeclaration::Special { .. }
                | HirDeclaration::Inline { .. }
                | HirDeclaration::Notinline { .. }
                | HirDeclaration::Optimize { .. }
                | HirDeclaration::DynamicExtent { .. }
                | HirDeclaration::Ignore { .. }
                | HirDeclaration::Ignorable { .. }
                | HirDeclaration::Unknown { .. } => {}
            }
        }
        self.register_declaration_symbols(&metadata.declarations)?;
        if scope == self.bindings.root_scope() {
            self.policy = metadata.policy;
        }
        let _ = self.metadata.scopes.insert(scope, metadata);
        Ok(())
    }

    /// Stores a lambda signature under a node handle issued by this builder.
    ///
    /// Signature shape and scope relationships are still checked by the shared
    /// validator; the handle only replaces the caller-supplied node identity.
    ///
    /// # Errors
    ///
    /// Returns `FormError` when the node handle is foreign or the lambda signature is invalid.
    pub fn set_lambda_signature_for_lambda_issued(
        &mut self,
        lambda: &IssuedNode,
        signature: LambdaSignature,
    ) -> Result<(), FormError> {
        if !lambda.belongs_to(&self.node_owner) {
            return Err(FormError::ForeignNode(lambda.id()));
        }
        self.set_lambda_signature(LambdaSignatureKey::Lambda(lambda.id()), signature)
    }

    /// Stores a local-function signature under a binding handle issued by this builder.
    ///
    /// Signature shape and group membership are still checked by the shared
    /// validator; the handle only replaces the caller-supplied binding identity.
    ///
    /// # Errors
    ///
    /// Returns `FormError` when the binding handle is foreign or the signature is invalid.
    pub fn set_lambda_signature_for_local_function_issued(
        &mut self,
        function: &BindingHandle,
        signature: LambdaSignature,
    ) -> Result<(), FormError> {
        self.bindings
            .binding_issued(function)
            .map_err(|_| FormError::ForeignBinding(function.id()))?;
        self.set_lambda_signature(LambdaSignatureKey::LocalFunction(function.id()), signature)
    }

    /// Adds a node in a scope handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `FormError::ForeignScope` for a foreign handle or `FormError::Id` if
    /// node allocation fails.
    pub fn alloc_node_issued(
        &mut self,
        scope: &ScopeHandle,
        kind: NodeKind,
    ) -> Result<IssuedNode, FormError> {
        let scope_id = scope.id();
        let scope = self
            .bindings
            .handle_scope_id(scope)
            .map_err(|_| FormError::ForeignScope(scope_id))?;
        let slot = self.nodes.len();
        let id = self
            .nodes
            .allocate(Node {
                scope,
                origin: self.default_origin,
                kind,
            })
            .map_err(FormError::Id)?;
        Ok(IssuedNode::new(id, slot, Arc::clone(&self.node_owner)))
    }

    /// Adds a root node handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `ForeignNode` when the handle belongs to another builder.
    pub fn add_root_issued(&mut self, node: &IssuedNode) -> Result<(), FormError> {
        if !node.belongs_to(&self.node_owner) {
            return Err(FormError::ForeignNode(node.id()));
        }
        // Issued nodes are owner-bound and the node arena is append-only.
        self.roots.push(node.id());
        Ok(())
    }

    /// Returns the kind for a node handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `ForeignNode` for a foreign handle.
    pub fn node_kind_issued(&self, node: &IssuedNode) -> Result<&NodeKind, FormError> {
        if !node.belongs_to(&self.node_owner) {
            return Err(FormError::ForeignNode(node.id()));
        }
        let node = self.nodes.get_by_validated_slot(node.slot());
        Ok(&node.kind)
    }

    /// Replaces the kind for a node handle issued by this builder.
    ///
    /// # Errors
    ///
    /// Returns `ForeignNode` for a foreign handle.
    pub fn set_node_kind_issued(
        &mut self,
        node: &IssuedNode,
        kind: NodeKind,
    ) -> Result<(), FormError> {
        if !node.belongs_to(&self.node_owner) {
            return Err(FormError::ForeignNode(node.id()));
        }
        let node = self.nodes.get_mut_by_validated_slot(node.slot());
        node.kind = kind;
        Ok(())
    }
}
