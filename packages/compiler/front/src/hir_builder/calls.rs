use ncl_hir::binding::ScopeHandle;
use ncl_hir::{CallTarget, MultipleValueOperation, NodeKind};

use crate::ast::{Expr, FunctionDesignator, Operator};

use super::HirBuildError;
use super::context::BuildContext;

impl BuildContext<'_> {
    pub(super) fn lower_call(
        &mut self,
        scope: &ScopeHandle,
        operator: &Operator,
        arguments: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let (target, arguments, binding) = match operator {
            Operator::Name(name) => {
                let (target, binding) = self.resolve_function_target(scope, name)?;
                if name.is_common_lisp("VALUES") && matches!(target, CallTarget::Global(_)) {
                    let values = arguments
                        .iter()
                        .map(|argument| self.lower_expr(argument, scope))
                        .collect::<Result<Vec<_>, _>>()?;
                    return self.node(
                        scope,
                        NodeKind::MultipleValues(MultipleValueOperation::Produce { values }),
                    );
                }
                if name.is_common_lisp("FUNCALL") && matches!(target, CallTarget::Global(_)) {
                    match arguments.split_first() {
                        Some((function, arguments)) => {
                            let function = self.lower_expr(function, scope)?;
                            let arguments = arguments
                                .iter()
                                .map(|argument| self.lower_expr(argument, scope))
                                .collect::<Result<Vec<_>, _>>()?;
                            (CallTarget::Value(function), arguments, None)
                        }
                        None => (target, Vec::new(), binding),
                    }
                } else {
                    let arguments = arguments
                        .iter()
                        .map(|argument| self.lower_expr(argument, scope))
                        .collect::<Result<Vec<_>, _>>()?;
                    (target, arguments, binding)
                }
            }
            Operator::GlobalName(name) => {
                let arguments = arguments
                    .iter()
                    .map(|argument| self.lower_expr(argument, scope))
                    .collect::<Result<Vec<_>, _>>()?;
                (CallTarget::Global(self.intern(name)?), arguments, None)
            }
            Operator::Lambda(lambda) => {
                let function = self.lower_lambda(scope, lambda)?;
                let arguments = arguments
                    .iter()
                    .map(|argument| self.lower_expr(argument, scope))
                    .collect::<Result<Vec<_>, _>>()?;
                (CallTarget::Value(function), arguments, None)
            }
        };
        let node = self.node_handle(scope, NodeKind::Call { target, arguments })?;
        self.record_function_use(binding.as_ref(), &node)?;
        Ok(node.id())
    }

    pub(super) fn lower_function_designator(
        &mut self,
        scope: &ScopeHandle,
        designator: &FunctionDesignator,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let (target, binding) = match designator {
            FunctionDesignator::Name(name) => self.resolve_function_target(scope, name)?,
            FunctionDesignator::Lambda(lambda) => {
                let function = self.lower_lambda(scope, lambda)?;
                (CallTarget::Value(function), None)
            }
        };
        let node = self.node_handle(scope, NodeKind::FunctionReference { target })?;
        self.record_function_use(binding.as_ref(), &node)?;
        Ok(node.id())
    }

    pub(super) fn record_function_use(
        &mut self,
        binding: Option<&ncl_hir::binding::BindingHandle>,
        node: &ncl_hir::control::IssuedNode,
    ) -> Result<(), HirBuildError> {
        if let Some(binding) = binding {
            self.form.bindings_mut().record_use_issued(
                binding,
                node,
                ncl_hir::binding::BindingUseKind::Read,
            )?;
        }
        Ok(())
    }
}
