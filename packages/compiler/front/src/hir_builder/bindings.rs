use ncl_hir::binding::{BindingHandle, BindingUseKind, ScopeHandle};
use ncl_hir::{
    CallTarget, LambdaAux, LambdaKey, LambdaOptional, LambdaSignature, LetBinding as HirLetBinding,
    LetKind, LocalFunctionDefinition, LocalFunctionKind, NodeKind,
};

use crate::ast::{Expr, LambdaExpr, LetBinding, LocalFunction};
use crate::declaration::Declaration;
use crate::symbols::SymbolRef;

use super::context::BuildContext;
use super::{HirBuildError, UnsupportedHirForm};

impl BuildContext<'_> {
    pub(super) fn lower_variable(
        &mut self,
        scope: &ScopeHandle,
        symbol: &SymbolRef,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let (target, binding) = self.resolved_variable(scope, symbol)?;
        let node = self.node_handle(scope, NodeKind::VariableReference { target })?;
        if let Some(binding) = binding {
            self.form
                .bindings_mut()
                .record_use_issued(&binding, &node, BindingUseKind::Read)?;
        }
        Ok(node.id())
    }

    pub(super) fn lower_let(
        &mut self,
        scope: &ScopeHandle,
        sequential: bool,
        bindings: &[LetBinding],
        declarations: &[Declaration],
        body: &[Expr],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let mut initializer_scopes = Vec::with_capacity(bindings.len());
        let mut binding_scopes = Vec::with_capacity(bindings.len());
        let mut binding_ids = Vec::with_capacity(bindings.len());
        let body_scope;

        let special_names = self.special_declarations(declarations)?;
        if sequential {
            let mut current = scope.clone();
            for binding in bindings {
                initializer_scopes.push(current.clone());
                current = self.push_scope(&current)?;
                let symbol = self.intern(&binding.name)?;
                if special_names.contains(&symbol) {
                    return Err(HirBuildError::Unrepresentable(
                        UnsupportedHirForm::SpecialBinding,
                    ));
                }
                let id = self.bind_variable(&current, symbol)?;
                binding_ids.push(id);
                binding_scopes.push(current.clone());
            }
            body_scope = self.push_scope(&current)?;
        } else {
            body_scope = self.push_scope(scope)?;
            for binding in bindings {
                initializer_scopes.push(scope.clone());
                let symbol = self.intern(&binding.name)?;
                if special_names.contains(&symbol) {
                    return Err(HirBuildError::Unrepresentable(
                        UnsupportedHirForm::SpecialBinding,
                    ));
                }
                let id = self.bind_variable(&body_scope, symbol)?;
                binding_ids.push(id);
                binding_scopes.push(body_scope.clone());
            }
        }

        self.push_scope_maps();
        self.attach_declarations(&body_scope, declarations)?;
        let hir_bindings = bindings
            .iter()
            .zip(&binding_ids)
            .zip(&initializer_scopes)
            .map(|((binding, id), initializer_scope)| {
                let initializer = binding
                    .value
                    .as_ref()
                    .map(|value| self.lower_expr(value, initializer_scope))
                    .transpose()?;
                Ok(HirLetBinding {
                    binding: *id,
                    initializer,
                })
            })
            .collect::<Result<Vec<_>, HirBuildError>>()?;
        let body_nodes = body
            .iter()
            .map(|form| self.lower_expr(form, &body_scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.pop_scope_maps();
        self.node(
            scope,
            NodeKind::Let {
                kind: if sequential {
                    LetKind::Sequential
                } else {
                    LetKind::Parallel
                },
                bindings: hir_bindings,
                initializer_scopes: initializer_scopes.iter().map(ScopeHandle::id).collect(),
                binding_scopes: binding_scopes.iter().map(ScopeHandle::id).collect(),
                body_scope: body_scope.id(),
                body: body_nodes,
            },
        )
    }

    pub(super) fn lower_setq(
        &mut self,
        scope: &ScopeHandle,
        pairs: &[(SymbolRef, Expr)],
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let mut assignments = Vec::with_capacity(pairs.len());
        for (name, value) in pairs {
            let value = self.lower_expr(value, scope)?;
            let (target, binding) = self.resolved_variable(scope, name)?;
            let node = self.node_handle(scope, NodeKind::Assignment { target, value })?;
            if let Some(binding) = binding {
                self.form.bindings_mut().record_use_issued(
                    &binding,
                    &node,
                    BindingUseKind::Write,
                )?;
            }
            assignments.push(node.id());
        }
        if assignments.is_empty() {
            return self.node(scope, NodeKind::Literal(ncl_hir::Literal::Nil));
        }
        if assignments.len() == 1
            && let [assignment] = assignments.as_slice()
        {
            return Ok(*assignment);
        }
        self.node(
            scope,
            NodeKind::Sequence {
                body_scope: scope.id(),
                forms: assignments,
            },
        )
    }

    pub(super) fn lower_lambda(
        &mut self,
        scope: &ScopeHandle,
        lambda: &LambdaExpr,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        if lambda.docstring.is_some() {
            return Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::Docstring,
            ));
        }
        let (body_scope, signature) = self.lambda_signature(scope, &lambda.lambda_list)?;
        self.push_scope_maps();
        self.enter_function();
        self.attach_declarations(&body_scope, &lambda.declarations)?;
        let body = lambda
            .body
            .iter()
            .map(|form| self.lower_expr(form, &body_scope))
            .collect::<Result<Vec<_>, _>>()?;
        self.leave_function();
        self.pop_scope_maps();
        let function = self.node_handle(
            scope,
            NodeKind::Lambda {
                parameters: Vec::new(),
                body_scope: body_scope.id(),
                body,
            },
        )?;
        self.form
            .set_lambda_signature_for_lambda_issued(&function, signature)?;
        self.node(
            scope,
            NodeKind::ClosureReference {
                function: function.id(),
            },
        )
    }

    fn lambda_signature(
        &mut self,
        scope: &ScopeHandle,
        lambda_list: &crate::lambda_list::LambdaList,
    ) -> Result<(ScopeHandle, LambdaSignature), HirBuildError> {
        if lambda_list.whole.is_some()
            || lambda_list.environment.is_some()
            || lambda_list.body.is_some()
        {
            return Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::LambdaPattern,
            ));
        }

        let mut current = scope.clone();
        let mut required = Vec::with_capacity(lambda_list.required.len());
        for name in &lambda_list.required {
            required.push(self.push_parameter_scope(&mut current, name)?);
        }

        let optional = self.optional_parameters(&mut current, &lambda_list.optional)?;

        let rest = if let Some(parameter) = &lambda_list.rest {
            Some(self.push_parameter_scope(&mut current, parameter)?)
        } else {
            None
        };

        let keys = self.key_parameters(&mut current, &lambda_list.keys)?;
        let aux = self.aux_parameters(&mut current, &lambda_list.aux)?;

        if current.id() == scope.id() {
            current = self.push_scope(scope)?;
        }
        Ok((
            current,
            LambdaSignature {
                required,
                optional,
                rest,
                keys,
                allow_other_keys: lambda_list.allow_other_keys,
                aux,
            },
        ))
    }

    fn optional_parameters(
        &mut self,
        current: &mut ScopeHandle,
        parameters: &[crate::lambda_list::OptionalParam],
    ) -> Result<Vec<LambdaOptional>, HirBuildError> {
        let mut optional = Vec::with_capacity(parameters.len());
        for parameter in parameters {
            Self::validate_parameter(&parameter.name)?;
            let initializer_scope = current.clone();
            let default = parameter
                .default
                .as_ref()
                .map(|form| self.lower_expr(form, &initializer_scope))
                .transpose()?;
            let binding = self.push_parameter_scope(current, &parameter.name)?;
            let supplied_p = self.supplied_parameter(current, parameter.supplied_p.as_ref())?;
            optional.push(LambdaOptional {
                binding,
                default,
                initializer_scope: initializer_scope.id(),
                supplied_p,
            });
        }
        Ok(optional)
    }

    fn key_parameters(
        &mut self,
        current: &mut ScopeHandle,
        parameters: &[crate::lambda_list::KeyParam],
    ) -> Result<Vec<LambdaKey>, HirBuildError> {
        let mut keys = Vec::with_capacity(parameters.len());
        for parameter in parameters {
            Self::validate_parameter(&parameter.name)?;
            let initializer_scope = current.clone();
            let default = parameter
                .default
                .as_ref()
                .map(|form| self.lower_expr(form, &initializer_scope))
                .transpose()?;
            *current = self.push_scope(current)?;
            let keyword = self.intern(&parameter.keyword)?;
            let binding = self.bind_parameter(current, &parameter.name)?;
            let supplied_p = self.supplied_parameter(current, parameter.supplied_p.as_ref())?;
            keys.push(LambdaKey {
                keyword,
                binding,
                default,
                initializer_scope: initializer_scope.id(),
                supplied_p,
            });
        }
        Ok(keys)
    }

    fn aux_parameters(
        &mut self,
        current: &mut ScopeHandle,
        parameters: &[crate::lambda_list::AuxParam],
    ) -> Result<Vec<LambdaAux>, HirBuildError> {
        let mut aux = Vec::with_capacity(parameters.len());
        for parameter in parameters {
            Self::validate_parameter(&parameter.name)?;
            let initializer_scope = current.clone();
            let default = parameter
                .default
                .as_ref()
                .map(|form| self.lower_expr(form, &initializer_scope))
                .transpose()?;
            let binding = self.push_parameter_scope(current, &parameter.name)?;
            aux.push(LambdaAux {
                binding,
                default,
                initializer_scope: initializer_scope.id(),
            });
        }
        Ok(aux)
    }

    fn push_parameter_scope(
        &mut self,
        current: &mut ScopeHandle,
        parameter: &crate::lambda_list::ParamName,
    ) -> Result<ncl_hir::BindingId, HirBuildError> {
        Self::validate_parameter(parameter)?;
        *current = self.push_scope(current)?;
        self.bind_parameter(current, parameter)
    }

    fn supplied_parameter(
        &mut self,
        scope: &ScopeHandle,
        parameter: Option<&crate::lambda_list::ParamName>,
    ) -> Result<Option<ncl_hir::BindingId>, HirBuildError> {
        parameter
            .map(|parameter| self.bind_parameter(scope, parameter))
            .transpose()
    }

    fn bind_parameter(
        &mut self,
        scope: &ScopeHandle,
        parameter: &crate::lambda_list::ParamName,
    ) -> Result<ncl_hir::BindingId, HirBuildError> {
        let Some(name) = parameter.symbol() else {
            return Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::LambdaPattern,
            ));
        };
        let symbol = self.intern(name)?;
        self.bind_variable(scope, symbol)
    }

    const fn validate_parameter(
        parameter: &crate::lambda_list::ParamName,
    ) -> Result<(), HirBuildError> {
        if parameter.symbol().is_some() {
            Ok(())
        } else {
            Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::LambdaPattern,
            ))
        }
    }

    pub(super) fn lower_local_functions(
        &mut self,
        scope: &ScopeHandle,
        definitions: &[LocalFunction],
        declarations: &[Declaration],
        body: &[Expr],
        recursive: bool,
    ) -> Result<ncl_hir::NodeId, HirBuildError> {
        let kind = if recursive {
            LocalFunctionKind::Labels
        } else {
            LocalFunctionKind::Flet
        };
        let mut names = Vec::with_capacity(definitions.len());
        for definition in definitions {
            names.push(self.intern(&definition.name)?);
        }
        let group = self.bind_local_functions(scope, kind, &names)?;
        let mut hir_definitions = Vec::with_capacity(definitions.len());
        let mut signatures = Vec::with_capacity(definitions.len());
        for (definition, function_binding) in definitions.iter().zip(group.definitions()) {
            let lambda = &definition.lambda;
            if lambda.docstring.is_some() {
                return Err(HirBuildError::Unrepresentable(
                    UnsupportedHirForm::Docstring,
                ));
            }
            let (body_scope, signature) =
                self.lambda_signature(function_binding.definition_scope(), &lambda.lambda_list)?;
            self.push_scope_maps();
            self.enter_function();
            self.attach_declarations(&body_scope, &lambda.declarations)?;
            let body_nodes = lambda
                .body
                .iter()
                .map(|form| self.lower_expr(form, &body_scope))
                .collect::<Result<Vec<_>, _>>()?;
            self.leave_function();
            self.pop_scope_maps();
            hir_definitions.push(LocalFunctionDefinition {
                binding: function_binding.binding().id(),
                definition_scope: function_binding.definition_scope().id(),
                parameters: Vec::new(),
                body_scope: body_scope.id(),
                body: body_nodes,
            });
            signatures.push((function_binding.binding().clone(), signature));
        }
        self.push_scope_maps();
        self.attach_declarations(group.body_scope(), declarations)?;
        let body_nodes = body
            .iter()
            .map(|form| self.lower_expr(form, group.body_scope()))
            .collect::<Result<Vec<_>, _>>()?;
        self.pop_scope_maps();
        let node = self.node(
            scope,
            NodeKind::LocalFunctions {
                kind,
                body_scope: group.body_scope().id(),
                definitions: hir_definitions,
                body: body_nodes,
            },
        )?;
        for (binding, signature) in signatures {
            self.form
                .set_lambda_signature_for_local_function_issued(&binding, signature)?;
        }
        Ok(node)
    }

    pub(super) fn resolve_function_target(
        &mut self,
        scope: &ScopeHandle,
        symbol: &SymbolRef,
    ) -> Result<(CallTarget, Option<BindingHandle>), HirBuildError> {
        let symbol_id = self.intern(symbol)?;
        let binding = self
            .form
            .bindings_mut()
            .resolve_function_issued(scope, symbol_id)?;
        binding.map_or(Ok((CallTarget::Global(symbol_id), None)), |binding| {
            let id = binding.id();
            Ok((CallTarget::Local(id), Some(binding)))
        })
    }
}
