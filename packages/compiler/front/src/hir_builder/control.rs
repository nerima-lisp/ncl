use ncl_hir::binding::ScopeHandle;
use ncl_hir::control::{IssuedBlock, IssuedExitTarget, IssuedFunction, IssuedTerminator};
use ncl_hir::{CleanupId, ExitTarget, NodeKind, TagbodyTag};

use crate::ast::{Expr, GoTag, TagbodyItem};
use crate::symbols::SymbolRef;

use super::context::BuildContext;
use super::{HirBuildError, UnsupportedHirForm};

enum TagbodyStep<'a> {
    Tag(IssuedBlock),
    Form(&'a Expr),
}

impl BuildContext<'_> {
    pub(super) fn lower_block(
        &mut self,
        scope: &ScopeHandle,
        name: &SymbolRef,
        body: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let symbol = self.intern(name)?;
        let block_handle = self.node_handle(
            scope,
            NodeKind::Block {
                name: symbol,
                body: Vec::new(),
            },
        )?;
        let block = block_handle.id();
        self.push_scope_maps();
        self.add_block_target(symbol, block);
        let body = body
            .iter()
            .map(|form| self.lower_expr(form, scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.pop_scope_maps();
        self.form
            .set_node_kind_issued(&block_handle, NodeKind::Block { name: symbol, body })?;
        Ok(block)
    }

    pub(super) fn lower_return_from(
        &mut self,
        scope: &ScopeHandle,
        name: &SymbolRef,
        value: Option<&Expr>,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let symbol = self.intern(name)?;
        let Some((target, cleanup_depth)) = self.find_block_target(symbol) else {
            return Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::UnknownBlock,
            ));
        };
        let value = value.map(|form| self.lower_expr(form, scope)).transpose()?;
        let cleanups = self.cleanups_from(cleanup_depth);
        if cleanups.is_empty() {
            self.node(scope, NodeKind::ReturnFrom { target, value })
        } else {
            let values = value.into_iter().collect();
            self.node(
                scope,
                NodeKind::NonLocalExit {
                    target: ExitTarget::Block(target),
                    values,
                    cleanups,
                },
            )
        }
    }

    pub(super) fn lower_tagbody(
        &mut self,
        scope: &ScopeHandle,
        items: &[TagbodyItem],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let tagbody_handle = self.node_handle(
            scope,
            NodeKind::Tagbody {
                tags: Vec::new(),
                forms: Vec::new(),
            },
        )?;
        let tagbody = tagbody_handle.id();
        let function = self
            .form
            .control_flow_mut()
            .begin_function_issued(&tagbody_handle)?;
        let entry_handle = self
            .form
            .control_flow_mut()
            .create_block_issued(&function)?;
        let entry = entry_handle.id();
        self.issued_blocks.push(entry_handle.clone());

        self.push_scope_maps();
        self.tagbody_owners.push(tagbody);
        let (tags, steps) = self.register_tagbody_tags(tagbody, &entry_handle, &function, items)?;
        let forms = self.lower_tagbody_forms(scope, entry_handle, entry, &steps)?;
        let _ = self.tagbody_owners.pop();
        self.pop_scope_maps();
        self.form
            .set_node_kind_issued(&tagbody_handle, NodeKind::Tagbody { tags, forms })?;
        Ok(tagbody)
    }

    fn lower_tagbody_forms(
        &mut self,
        scope: &ScopeHandle,
        entry_handle: IssuedBlock,
        entry: ncl_hir::BlockId,
        steps: &[TagbodyStep<'_>],
    ) -> Result<Vec<ncl_hir::NodeId>, HirBuildError> {
        let mut forms = Vec::new();
        let mut current_handle = entry_handle;
        let mut current = entry;
        let mut current_terminated = false;
        for step in steps {
            match step {
                TagbodyStep::Tag(target_handle) => {
                    let target_handle = target_handle.clone();
                    let target = target_handle.id();
                    if current != target && !current_terminated {
                        self.form.control_flow_mut().set_terminator_issued(
                            &current_handle,
                            IssuedTerminator::Jump(target_handle.clone()),
                        )?;
                    }
                    current_handle = target_handle;
                    current = target;
                    current_terminated = false;
                }
                TagbodyStep::Form(form) => {
                    let node = self.lower_expr(form, scope)?;
                    forms.push(node);
                    if !current_terminated {
                        let node_handle = self.issued_node(node).clone();
                        self.form
                            .control_flow_mut()
                            .append_operation_issued(&current_handle, &node_handle)?;
                        if let Some(terminator) = self.exit_terminator(node)? {
                            self.form
                                .control_flow_mut()
                                .set_terminator_issued(&current_handle, terminator)?;
                            current_terminated = true;
                        }
                    }
                }
            }
        }
        if !current_terminated {
            self.form.control_flow_mut().set_terminator_issued(
                &current_handle,
                IssuedTerminator::Return { values: Vec::new() },
            )?;
        }
        Ok(forms)
    }

    fn register_tagbody_tags<'a>(
        &mut self,
        tagbody: ncl_hir::NodeId,
        entry_handle: &IssuedBlock,
        function: &IssuedFunction,
        items: &'a [TagbodyItem],
    ) -> Result<(Vec<TagbodyTag>, Vec<TagbodyStep<'a>>), HirBuildError> {
        let mut tags = Vec::new();
        let mut steps = Vec::with_capacity(items.len());
        let mut has_form_before_first_tag = false;
        for item in items {
            match item {
                TagbodyItem::Tag(name) => {
                    let symbol = self.intern(&name.as_symbol())?;
                    if self.has_current_tag_target(symbol) {
                        return Err(HirBuildError::Unrepresentable(
                            UnsupportedHirForm::DuplicateTag,
                        ));
                    }
                    let target = if tags.is_empty() && !has_form_before_first_tag {
                        entry_handle.clone()
                    } else {
                        let block = self.form.control_flow_mut().create_block_issued(function)?;
                        self.issued_blocks.push(block.clone());
                        block
                    };
                    self.add_tag_target(symbol, target.id(), tagbody);
                    tags.push(TagbodyTag {
                        name: symbol,
                        block: target.id(),
                    });
                    steps.push(TagbodyStep::Tag(target));
                }
                TagbodyItem::Form(form) if tags.is_empty() => {
                    has_form_before_first_tag = true;
                    steps.push(TagbodyStep::Form(form));
                }
                TagbodyItem::Form(form) => steps.push(TagbodyStep::Form(form)),
            }
        }
        Ok((tags, steps))
    }

    pub(super) fn lower_go(
        &mut self,
        scope: &ScopeHandle,
        tag: &GoTag,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let symbol = self.intern(&tag.as_symbol())?;
        let Some(target) = self.find_tag_target(symbol) else {
            return Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::UnknownTag,
            ));
        };
        let cleanups = self.cleanups_from(target.cleanup_depth);
        if cleanups.is_empty()
            && target.function_depth == self.function_depth
            && self.tagbody_owners.last().copied() == Some(target.owner)
        {
            self.node(
                scope,
                NodeKind::Go {
                    target: target.block,
                },
            )
        } else {
            self.node(
                scope,
                NodeKind::NonLocalExit {
                    target: ExitTarget::Tag(target.block),
                    values: Vec::new(),
                    cleanups,
                },
            )
        }
    }

    pub(super) fn lower_catch(
        &mut self,
        scope: &ScopeHandle,
        tag: &Expr,
        body: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let tag = self.lower_expr(tag, scope)?;
        let body = body
            .iter()
            .map(|form| self.lower_expr(form, scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.node(scope, NodeKind::Catch { tag, body })
    }

    pub(super) fn lower_throw(
        &mut self,
        scope: &ScopeHandle,
        tag: &Expr,
        value: &Expr,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let tag = self.lower_expr(tag, scope)?;
        let value = self.lower_expr(value, scope)?;
        let cleanups = self.cleanups_from(0);
        if cleanups.is_empty() {
            self.node(scope, NodeKind::Throw { tag, value })
        } else {
            self.node(
                scope,
                NodeKind::NonLocalExit {
                    target: ExitTarget::Dynamic(tag),
                    values: vec![value],
                    cleanups,
                },
            )
        }
    }

    pub(super) fn lower_unwind_protect(
        &mut self,
        scope: &ScopeHandle,
        protected: &Expr,
        cleanup: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let cleanup_id = CleanupId::try_from_index(self.form_id, self.next_cleanup)?;
        self.next_cleanup = self.next_cleanup.checked_add(1).ok_or(HirBuildError::Id(
            ncl_hir::IdError::IndexOverflow {
                index: self.next_cleanup,
            },
        ))?;
        self.cleanups.push(cleanup_id);
        let protected = self.lower_expr(protected, scope)?;
        self.cleanups.pop();
        let cleanup_forms = cleanup
            .iter()
            .map(|form| self.lower_expr(form, scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.node(
            scope,
            NodeKind::UnwindProtect {
                cleanup: cleanup_id,
                protected,
                cleanup_forms,
            },
        )
    }

    pub(super) fn lower_progv(
        &mut self,
        scope: &ScopeHandle,
        symbols: &Expr,
        values: &Expr,
        body: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let symbols = self.lower_expr(symbols, scope)?;
        let values = self.lower_expr(values, scope)?;
        let body = body
            .iter()
            .map(|form| self.lower_expr(form, scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.node(
            scope,
            NodeKind::DynamicBinding {
                symbols,
                values,
                body,
            },
        )
    }

    fn cleanups_from(&self, depth: usize) -> Vec<CleanupId> {
        self.cleanups.iter().skip(depth).rev().copied().collect()
    }

    fn exit_terminator(
        &self,
        node: ncl_hir::NodeId,
    ) -> Result<Option<IssuedTerminator>, HirBuildError> {
        let kind = self.form.node_kind_issued(self.issued_node(node))?.clone();
        Ok(Some(match kind {
            NodeKind::Go { target } => IssuedTerminator::Jump(self.issued_block(target).clone()),
            NodeKind::ReturnFrom { target, value } => IssuedTerminator::NonLocalExit {
                target: IssuedExitTarget::Block(self.issued_node(target).clone()),
                values: value
                    .into_iter()
                    .map(|value| self.issued_node(value).clone())
                    .collect(),
                cleanups: Vec::new(),
            },
            NodeKind::Throw { tag, value } => IssuedTerminator::NonLocalExit {
                target: IssuedExitTarget::Dynamic(self.issued_node(tag).clone()),
                values: vec![self.issued_node(value).clone()],
                cleanups: Vec::new(),
            },
            NodeKind::NonLocalExit {
                target,
                values,
                cleanups,
            } => IssuedTerminator::NonLocalExit {
                target: match target {
                    ExitTarget::Block(node) => {
                        IssuedExitTarget::Block(self.issued_node(node).clone())
                    }
                    ExitTarget::Tag(block) => {
                        IssuedExitTarget::Tag(self.issued_block(block).clone())
                    }
                    ExitTarget::Dynamic(node) => {
                        IssuedExitTarget::Dynamic(self.issued_node(node).clone())
                    }
                    // check-added-lines: allow(wildcard) ExitTarget is non_exhaustive and future variants have no issued-handle mapping
                    _ => {
                        return Err(HirBuildError::Unrepresentable(
                            UnsupportedHirForm::UnrecognizedExitTarget,
                        ));
                    }
                },
                values: values
                    .into_iter()
                    .map(|value| self.issued_node(value).clone())
                    .collect(),
                cleanups,
            },
            _ => return Ok(None), // check-added-lines: allow(wildcard) only exit nodes produce this marker
        }))
    }
}
