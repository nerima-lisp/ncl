//! Block-level liveness over the control flow the backends lower: terminator
//! successors, and the edge a non-local exit takes from a protected block to
//! the handler of its region.

use std::collections::{BTreeSet, HashMap, HashSet};

use ncl_ir::{BlockId, Function, HandlerRegion, Op, OpKind, Terminator, ValueId};

use super::{operands_of_op, operands_of_terminator};

pub(super) struct Liveness {
    /// Values live on entry to each block, by block index, without its params.
    pub live_in: Vec<BTreeSet<ValueId>>,
    /// Values live on exit from each block, by block index.
    pub live_out: Vec<BTreeSet<ValueId>>,
    /// Values a handler reads after a non-local exit, and handler params.
    pub handler_values: HashSet<ValueId>,
}

pub fn successors(terminator: &Terminator) -> Vec<BlockId> {
    match terminator {
        Terminator::Jump { target, .. } => vec![*target],
        Terminator::Branch {
            then_target,
            else_target,
            ..
        } => vec![*then_target, *else_target],
        Terminator::Switch { cases, default, .. } => cases
            .iter()
            .map(|(_, target, _)| *target)
            .chain([*default])
            .collect(),
        Terminator::CallReturn { .. }
        | Terminator::TailCall { .. }
        | Terminator::Return { .. }
        | Terminator::Throw { .. }
        | Terminator::Unreachable => Vec::new(),
    }
}

/// The params a non-local exit out of `block` writes: those of the handler of
/// every region that protects it.
pub(super) fn exit_params(
    function: &Function,
    block: BlockId,
) -> impl Iterator<Item = ValueId> + '_ {
    function
        .handler_regions
        .iter()
        .filter(move |region| region.protected.contains(&block))
        .flat_map(|region| {
            function
                .blocks
                .iter()
                .filter(|candidate| candidate.id == region.handler)
        })
        .flat_map(|handler| handler.params.iter().map(|param| param.value))
}

/// Turns the values live after `op` into the values live before it.
pub(super) fn step_back(live: &mut BTreeSet<ValueId>, op: &Op, regions: &[HandlerRegion]) {
    for (value, _) in &op.results {
        live.remove(value);
    }
    let mut operands = Vec::new();
    operands_of_op(&op.kind, &mut operands);
    live.extend(operands);
    // The region table, not the op, names what entering a handler reads.
    if let OpKind::EnterHandler { region } = op.kind {
        for entered in regions.iter().filter(|candidate| candidate.id == region) {
            live.extend(entered.catch_tag);
            live.extend(entered.binding_targets.iter().copied());
        }
    }
}

/// Solves the backward liveness equations. The sets only grow and are bounded
/// by the values of `function`, so the iteration reaches a fixed point.
pub(super) fn analyze(function: &Function) -> Liveness {
    let index = function
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.id, index))
        .collect::<HashMap<_, _>>();
    let mut live_in = vec![BTreeSet::new(); function.blocks.len()];
    let mut live_out = vec![BTreeSet::new(); function.blocks.len()];
    let mut handler_values = HashSet::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (position, block) in function.blocks.iter().enumerate().rev() {
            let mut live = BTreeSet::new();
            for target in successors(&block.terminator) {
                if let Some(values) = index.get(&target).and_then(|&at| live_in.get(at)) {
                    live.extend(values.iter().copied());
                }
            }
            // Any call in the block may leave for the handler, so what the
            // handler reads stays live to the end of the block.
            for region in function
                .handler_regions
                .iter()
                .filter(|region| region.protected.contains(&block.id))
            {
                let mut read = region
                    .binding_targets
                    .iter()
                    .copied()
                    .chain(region.catch_tag)
                    .collect::<BTreeSet<_>>();
                if let Some(&at) = index.get(&region.handler) {
                    read.extend(live_in.get(at).into_iter().flatten().copied());
                    if let Some(handler) = function.blocks.get(at) {
                        handler_values.extend(handler.params.iter().map(|param| param.value));
                    }
                }
                handler_values.extend(read.iter().copied());
                live.extend(read);
            }
            if let Some(out) = live_out.get_mut(position) {
                out.clone_from(&live);
            }
            let mut operands = Vec::new();
            operands_of_terminator(&block.terminator, &mut operands);
            live.extend(operands);
            for op in block.ops.iter().rev() {
                step_back(&mut live, op, &function.handler_regions);
            }
            for param in &block.params {
                live.remove(&param.value);
            }
            if let Some(entry) = live_in.get_mut(position)
                && *entry != live
            {
                *entry = live;
                changed = true;
            }
        }
    }
    Liveness {
        live_in,
        live_out,
        handler_values,
    }
}
