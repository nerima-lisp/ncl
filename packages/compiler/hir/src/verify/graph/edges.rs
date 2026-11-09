use super::{Edge, EdgeKind, Verifier};
use crate::control::ExitTarget;
use crate::ids::{CleanupId, NodeId};
use crate::node::{CallTarget, LocalFunctionDefinition, MultipleValueOperation, Node, NodeKind};

impl Verifier<'_> {
    pub(super) fn node_edges(id: NodeId, node: &Node, edges: &mut Vec<Edge>) {
        match &node.kind {
            NodeKind::Literal(_)
            | NodeKind::VariableReference { .. }
            | NodeKind::Go { .. }
            | NodeKind::CheckType { .. } => {}
            NodeKind::FunctionReference { target } => {
                if let CallTarget::Value(target) = target {
                    push_preserved(edges, *target);
                }
            }
            NodeKind::ClosureReference { function } => push_preserved(edges, *function),
            NodeKind::Assignment { value, .. }
            | NodeKind::TypeAssertion { value, .. }
            | NodeKind::RuntimeCheck { value, .. }
            | NodeKind::TopLevelDefinition { value, .. } => push_preserved(edges, *value),
            NodeKind::Let { bindings, body, .. } => {
                for initializer in bindings.iter().filter_map(|binding| binding.initializer) {
                    push_preserved(edges, initializer);
                }
                extend_preserved(edges, body);
            }
            NodeKind::DynamicBinding {
                symbols,
                values,
                body,
            } => {
                push_preserved(edges, *symbols);
                push_preserved(edges, *values);
                extend_preserved(edges, body);
            }
            NodeKind::Lambda { body, .. } => extend_function_body(edges, body),
            NodeKind::LocalFunctions {
                definitions, body, ..
            } => Self::local_function_edges(definitions, body, edges),
            NodeKind::Call { target, arguments } => {
                if let CallTarget::Value(target) = target {
                    push_preserved(edges, *target);
                }
                extend_preserved(edges, arguments);
            }
            NodeKind::If {
                test,
                then_branch,
                else_branch,
            } => {
                push_preserved(edges, *test);
                push_preserved(edges, *then_branch);
                if let Some(branch) = else_branch {
                    push_preserved(edges, *branch);
                }
            }
            NodeKind::Sequence { forms, .. } | NodeKind::Block { body: forms, .. } => {
                extend_preserved(edges, forms);
            }
            NodeKind::ReturnFrom { value, .. } => {
                if let Some(value) = value {
                    push_preserved(edges, *value);
                }
            }
            NodeKind::Tagbody { forms, .. } => {
                edges.extend(forms.iter().copied().map(|target| Edge {
                    target,
                    kind: EdgeKind::TagbodyBody(id),
                }));
            }
            NodeKind::Catch { tag, body } => {
                push_preserved(edges, *tag);
                extend_preserved(edges, body);
            }
            NodeKind::Throw { tag, value } => {
                push_preserved(edges, *tag);
                push_preserved(edges, *value);
            }
            NodeKind::UnwindProtect {
                cleanup,
                protected,
                cleanup_forms,
            } => Self::unwind_protect_edges(*cleanup, *protected, cleanup_forms, edges),
            NodeKind::NonLocalExit { target, values, .. } => {
                if let ExitTarget::Dynamic(tag) = target {
                    push_preserved(edges, *tag);
                }
                extend_preserved(edges, values);
            }
            NodeKind::MultipleValues(operation) => Self::multiple_value_edges(operation, edges),
            NodeKind::KnownFunctionOperation { arguments, .. }
            | NodeKind::SequenceOperation { arguments, .. }
            | NodeKind::ArrayOperation { arguments, .. } => extend_preserved(edges, arguments),
            NodeKind::CompileTimeForm { form, .. } | NodeKind::LoadTimeValue { form, .. } => {
                push_preserved(edges, *form);
            }
        }
    }

    fn multiple_value_edges(operation: &MultipleValueOperation, edges: &mut Vec<Edge>) {
        match operation {
            MultipleValueOperation::Produce { values }
            | MultipleValueOperation::Return { values } => extend_preserved(edges, values),
            MultipleValueOperation::Bind { value, body, .. } => {
                push_preserved(edges, *value);
                extend_preserved(edges, body);
            }
            MultipleValueOperation::Call {
                function,
                arguments,
            } => {
                push_preserved(edges, *function);
                extend_preserved(edges, arguments);
            }
            MultipleValueOperation::Prog1 { first, rest } => {
                push_preserved(edges, *first);
                extend_preserved(edges, rest);
            }
        }
    }

    fn local_function_edges(
        definitions: &[LocalFunctionDefinition],
        body: &[NodeId],
        edges: &mut Vec<Edge>,
    ) {
        for definition in definitions {
            extend_function_body(edges, &definition.body);
        }
        extend_preserved(edges, body);
    }

    fn unwind_protect_edges(
        cleanup: CleanupId,
        protected: NodeId,
        cleanup_forms: &[NodeId],
        edges: &mut Vec<Edge>,
    ) {
        edges.push(Edge {
            target: protected,
            kind: EdgeKind::Protected(cleanup),
        });
        extend_preserved(edges, cleanup_forms);
    }
}

fn push_preserved(edges: &mut Vec<Edge>, target: NodeId) {
    edges.push(Edge {
        target,
        kind: EdgeKind::Preserve,
    });
}

fn extend_preserved(edges: &mut Vec<Edge>, targets: &[NodeId]) {
    edges.extend(targets.iter().copied().map(|target| Edge {
        target,
        kind: EdgeKind::Preserve,
    }));
}

fn extend_function_body(edges: &mut Vec<Edge>, body: &[NodeId]) {
    edges.extend(body.iter().copied().map(|target| Edge {
        target,
        kind: EdgeKind::FunctionBody,
    }));
}
