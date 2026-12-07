//! Evaluation-graph acyclicity and dynamic cleanup/tag context verification.

use std::collections::{HashMap, HashSet};

use super::{Verifier, VerifyError};
use crate::control::{ExitTarget, Terminator};
use crate::ids::{CleanupId, NodeId};
use crate::node::NodeKind;

#[path = "graph/edges.rs"]
mod edges;

#[derive(Clone, Copy)]
enum EdgeKind {
    Preserve,
    Protected(CleanupId),
    FunctionBody,
    TagbodyBody(NodeId),
    GraphOnly,
}

#[derive(Clone, Copy)]
struct Edge {
    target: NodeId,
    kind: EdgeKind,
}

#[derive(Clone)]
struct Context {
    cleanups: Vec<Vec<CleanupId>>,
    tagbodies: HashSet<NodeId>,
    nonlocal_tagbodies: HashSet<NodeId>,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            cleanups: vec![Vec::new()],
            tagbodies: HashSet::new(),
            nonlocal_tagbodies: HashSet::new(),
        }
    }
}

struct CfgExit {
    owner: NodeId,
    source: Option<NodeId>,
    target: ExitTarget,
    cleanups: Vec<CleanupId>,
}

impl Verifier<'_> {
    pub(super) fn verify_node_graph(&self) -> Result<(), VerifyError> {
        let ids = self
            .input
            .nodes
            .iter()
            .map(|(index, _)| NodeId::try_from_index(self.input.form, index))
            .collect::<Result<Vec<_>, _>>()?;
        let positions = ids
            .iter()
            .copied()
            .enumerate()
            .map(|(position, id)| (id, position))
            .collect::<HashMap<_, _>>();
        let mut edges = vec![Vec::new(); ids.len()];
        let mut cfg_exits = Vec::new();

        for (position, id) in ids.iter().copied().enumerate() {
            let node = self.node_ref(id)?;
            let outgoing = edges
                .get_mut(position)
                .ok_or(VerifyError::InvalidNode(id))?;
            Self::node_edges(id, node, outgoing);
        }
        for flow in self.input.control_flow.functions() {
            let owner = flow.function();
            let position = positions
                .get(&owner)
                .copied()
                .ok_or(VerifyError::InvalidNode(owner))?;
            let outgoing = edges
                .get_mut(position)
                .ok_or(VerifyError::InvalidNode(owner))?;
            for block_id in flow.blocks() {
                let block = self
                    .input
                    .control_flow
                    .block(*block_id)
                    .ok_or(VerifyError::InvalidBlock(*block_id))?;
                for operation in block.operations() {
                    outgoing.push(Edge {
                        target: *operation,
                        kind: EdgeKind::GraphOnly,
                    });
                }
                self.terminator_edges(
                    owner,
                    block.operations(),
                    block.terminator(),
                    outgoing,
                    &mut cfg_exits,
                );
            }
        }
        for (owner, default) in self.input.function_default_edges {
            let position = positions
                .get(owner)
                .copied()
                .ok_or(VerifyError::InvalidNode(*owner))?;
            edges
                .get_mut(position)
                .ok_or(VerifyError::InvalidNode(*owner))?
                .push(Edge {
                    target: *default,
                    kind: EdgeKind::FunctionBody,
                });
        }

        let mut indexed_edges = vec![Vec::new(); ids.len()];
        let mut indegree = vec![0_usize; ids.len()];
        for (source, outgoing) in edges.iter().enumerate() {
            for edge in outgoing {
                let target = positions
                    .get(&edge.target)
                    .copied()
                    .ok_or(VerifyError::InvalidNode(edge.target))?;
                let degree = indegree
                    .get_mut(target)
                    .ok_or(VerifyError::InvalidNode(edge.target))?;
                *degree += 1;
                indexed_edges
                    .get_mut(source)
                    .ok_or(VerifyError::InvalidNode(edge.target))?
                    .push((target, edge.target, edge.kind));
            }
        }

        let order = Self::acyclic_order(&ids, &indexed_edges)?;
        self.verify_contexts(&positions, &indexed_edges, &indegree, &order, &cfg_exits)
    }

    fn terminator_edges(
        &self,
        owner: NodeId,
        operations: &[NodeId],
        terminator: &Terminator,
        edges: &mut Vec<Edge>,
        cfg_exits: &mut Vec<CfgExit>,
    ) {
        let edge = |target| Edge {
            target,
            kind: EdgeKind::GraphOnly,
        };
        match terminator {
            Terminator::Conditional { condition, .. } => edges.push(edge(*condition)),
            Terminator::Return { values } => {
                edges.extend(values.iter().copied().map(edge));
            }
            Terminator::NonLocalExit {
                target,
                values,
                cleanups,
            } => {
                if let ExitTarget::Dynamic(tag) = target {
                    edges.push(edge(*tag));
                }
                edges.extend(values.iter().copied().map(edge));
                let source_node = operations.last().copied().filter(|id| {
                    self.input.nodes.get(*id).is_some_and(|node| {
                        matches!(
                            &node.kind,
                            NodeKind::NonLocalExit {
                                target: node_target,
                                values: node_values,
                                cleanups: node_cleanups,
                                ..
                            } if node_target == target
                                && node_values == values
                                && node_cleanups == cleanups
                        )
                    })
                });
                cfg_exits.push(CfgExit {
                    owner,
                    source: source_node,
                    target: *target,
                    cleanups: cleanups.clone(),
                });
            }
            Terminator::Jump(_) | Terminator::Unreachable => {}
        }
    }

    fn acyclic_order(
        ids: &[NodeId],
        edges: &[Vec<(usize, NodeId, EdgeKind)>],
    ) -> Result<Vec<NodeId>, VerifyError> {
        let mut colors = vec![0_u8; ids.len()];
        let mut order = Vec::with_capacity(ids.len());
        for (start, start_id) in ids.iter().copied().enumerate() {
            if colors
                .get(start)
                .copied()
                .ok_or(VerifyError::InvalidNode(start_id))?
                != 0
            {
                continue;
            }
            *colors
                .get_mut(start)
                .ok_or(VerifyError::InvalidNode(start_id))? = 1;
            let mut stack = vec![(start, start_id, 0_usize)];
            while let Some((node, node_id, edge_index)) = stack.last().copied() {
                let outgoing = edges.get(node).ok_or(VerifyError::InvalidNode(node_id))?;
                if edge_index >= outgoing.len() {
                    *colors
                        .get_mut(node)
                        .ok_or(VerifyError::InvalidNode(node_id))? = 2;
                    order.push(node_id);
                    let _ = stack.pop();
                    continue;
                }
                let (target, target_id, _) = outgoing
                    .get(edge_index)
                    .copied()
                    .ok_or(VerifyError::InvalidNode(node_id))?;
                let Some((_, _, next_edge_index)) = stack.last_mut() else {
                    return Err(VerifyError::InvalidNode(node_id));
                };
                *next_edge_index += 1;
                let color = colors
                    .get(target)
                    .copied()
                    .ok_or(VerifyError::InvalidNode(target_id))?;
                if color == 0 {
                    *colors
                        .get_mut(target)
                        .ok_or(VerifyError::InvalidNode(target_id))? = 1;
                    stack.push((target, target_id, 0));
                } else if color == 1 {
                    return Err(VerifyError::CyclicNode(target_id));
                }
            }
        }
        order.reverse();
        Ok(order)
    }

    fn initial_contexts(
        &self,
        positions: &HashMap<NodeId, usize>,
        indegree: &[usize],
    ) -> Result<Vec<Option<Context>>, VerifyError> {
        let mut incoming = vec![None::<Context>; positions.len()];
        for root in self.input.roots {
            let position = positions
                .get(root)
                .copied()
                .ok_or(VerifyError::InvalidNode(*root))?;
            let target = incoming
                .get_mut(position)
                .ok_or(VerifyError::InvalidNode(*root))?;
            merge_context(target, Context::default());
        }
        for (id, position) in positions {
            let degree = indegree
                .get(*position)
                .ok_or(VerifyError::InvalidNode(*id))?;
            if *degree == 0 {
                let target = incoming
                    .get_mut(*position)
                    .ok_or(VerifyError::InvalidNode(*id))?;
                merge_context(target, Context::default());
            }
        }
        Ok(incoming)
    }

    fn verify_contexts(
        &self,
        positions: &HashMap<NodeId, usize>,
        edges: &[Vec<(usize, NodeId, EdgeKind)>],
        indegree: &[usize],
        order: &[NodeId],
        cfg_exits: &[CfgExit],
    ) -> Result<(), VerifyError> {
        let mut incoming = self.initial_contexts(positions, indegree)?;
        let mut target_contexts = HashMap::new();
        for id in order {
            let position = positions
                .get(id)
                .copied()
                .ok_or(VerifyError::InvalidNode(*id))?;
            let context = incoming
                .get_mut(position)
                .ok_or(VerifyError::InvalidNode(*id))?
                .take()
                .unwrap_or_default();
            let node = self.node_ref(*id)?;
            let _ = target_contexts.insert(*id, context.clone());
            let mut node_context = context.clone();
            if matches!(&node.kind, NodeKind::Tagbody { .. }) {
                let _ = node_context.tagbodies.insert(*id);
            }
            if let NodeKind::NonLocalExit {
                target, cleanups, ..
            } = &node.kind
            {
                self.verify_exit_context(*id, *target, cleanups, &context, &target_contexts)?;
            }
            if let NodeKind::ReturnFrom { target, .. } = &node.kind {
                self.verify_exit_context(
                    *id,
                    ExitTarget::Block(*target),
                    &[],
                    &context,
                    &target_contexts,
                )?;
            }
            if let NodeKind::Go { target } = &node.kind
                && !self.tag_blocks.get(target).is_some_and(|owner| {
                    context.tagbodies.contains(owner) && !context.nonlocal_tagbodies.contains(owner)
                })
            {
                return Err(VerifyError::InvalidTagTarget(*target));
            }
            if let NodeKind::Go { target } = &node.kind {
                self.verify_exit_context(
                    *id,
                    ExitTarget::Tag(*target),
                    &[],
                    &context,
                    &target_contexts,
                )?;
            }
            let cfg_owner_context = if matches!(&node.kind, NodeKind::Lambda { .. }) {
                Context::default()
            } else {
                node_context.clone()
            };
            self.verify_cfg_exits(
                *id,
                &node_context,
                &cfg_owner_context,
                cfg_exits,
                &target_contexts,
            )?;

            let outgoing = edges.get(position).ok_or(VerifyError::InvalidNode(*id))?;
            for (target, target_id, kind) in outgoing {
                let mut outgoing = context.clone();
                match kind {
                    EdgeKind::Preserve => {}
                    EdgeKind::Protected(cleanup) => {
                        for stack in &mut outgoing.cleanups {
                            stack.push(*cleanup);
                        }
                    }
                    EdgeKind::FunctionBody => {
                        // A closure exit can use the cleanup while running inside its dynamic extent.
                        outgoing
                            .nonlocal_tagbodies
                            .extend(outgoing.tagbodies.iter().copied());
                    }
                    EdgeKind::TagbodyBody(tagbody) => {
                        let _ = outgoing.tagbodies.insert(*tagbody);
                    }
                    EdgeKind::GraphOnly => {
                        let operation = *target_id;
                        if let NodeKind::Go { target } = &self.node_ref(operation)?.kind
                            && !self.tag_blocks.get(target).is_some_and(|owner| {
                                cfg_owner_context.tagbodies.contains(owner)
                                    && !cfg_owner_context.nonlocal_tagbodies.contains(owner)
                            })
                        {
                            return Err(VerifyError::InvalidTagTarget(*target));
                        }
                        continue;
                    }
                }
                let target_context = incoming
                    .get_mut(*target)
                    .ok_or(VerifyError::InvalidNode(*target_id))?;
                merge_context(target_context, outgoing);
            }
        }
        Ok(())
    }

    fn verify_cfg_exits(
        &self,
        id: NodeId,
        node_context: &Context,
        cfg_owner_context: &Context,
        cfg_exits: &[CfgExit],
        target_contexts: &HashMap<NodeId, Context>,
    ) -> Result<(), VerifyError> {
        for exit in cfg_exits
            .iter()
            .filter(|exit| exit.source == Some(id) || (exit.source.is_none() && exit.owner == id))
        {
            if exit.source.is_none()
                && let Some(cleanup) = exit.cleanups.first()
            {
                return Err(VerifyError::CleanupNotEnclosingExit {
                    node: exit.owner,
                    cleanup: *cleanup,
                });
            }
            let exit_context = if exit.source.is_some() {
                node_context
            } else {
                cfg_owner_context
            };
            self.verify_exit_context(
                exit.source.unwrap_or(exit.owner),
                exit.target,
                &exit.cleanups,
                exit_context,
                target_contexts,
            )?;
        }
        Ok(())
    }

    fn verify_exit_context(
        &self,
        node: NodeId,
        target: ExitTarget,
        cleanups: &[CleanupId],
        context: &Context,
        target_contexts: &HashMap<NodeId, Context>,
    ) -> Result<(), VerifyError> {
        for cleanup in cleanups {
            if context
                .cleanups
                .iter()
                .any(|stack| !stack.contains(cleanup))
            {
                return Err(VerifyError::CleanupNotEnclosingExit {
                    node,
                    cleanup: *cleanup,
                });
            }
        }
        let target_node = match target {
            ExitTarget::Block(block) => Some(block),
            ExitTarget::Tag(block) => self.tag_blocks.get(&block).copied(),
            ExitTarget::Dynamic(_) | ExitTarget::Function(_) => None,
        };
        let target_context = target_node.and_then(|id| target_contexts.get(&id));
        let matches_target = |stack: &[CleanupId], target: &[CleanupId]| {
            stack.starts_with(target)
                && stack
                    .iter()
                    .skip(target.len())
                    .rev()
                    .copied()
                    .eq(cleanups.iter().copied())
        };
        if context.cleanups.iter().any(|stack| {
            target_context.map_or_else(
                || !matches_target(stack, &[]),
                |target| {
                    !target
                        .cleanups
                        .iter()
                        .any(|prefix| matches_target(stack, prefix))
                },
            )
        }) {
            return Err(VerifyError::CleanupStackMismatch { node });
        }
        if let ExitTarget::Tag(block) = target {
            let owner = self
                .tag_blocks
                .get(&block)
                .copied()
                .ok_or(VerifyError::InvalidTagTarget(block))?;
            if !context.tagbodies.contains(&owner) {
                return Err(VerifyError::InvalidTagTarget(block));
            }
        }
        Ok(())
    }
}

fn merge_context(target: &mut Option<Context>, incoming: Context) {
    if let Some(target) = target {
        for stack in incoming.cleanups {
            if !target.cleanups.contains(&stack) {
                target.cleanups.push(stack);
            }
        }
        target
            .tagbodies
            .retain(|id| incoming.tagbodies.contains(id));
        target
            .nonlocal_tagbodies
            .extend(incoming.nonlocal_tagbodies.iter().copied());
    } else {
        *target = Some(incoming);
    }
}
