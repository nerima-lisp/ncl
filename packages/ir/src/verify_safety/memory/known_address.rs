use super::verify_detail;
use crate::{BasicBlock, BlockId, Convert, Function, Op, OpKind, Ty, ValueId};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
#[path = "known_address_tests.rs"]
mod known_address_tests;

/// Where the results of an operation get their address provenance from.
enum Origin {
    Address,
    Copy(ValueId),
    Unproven,
}

/// Returns the values whose origin can be traced to a typed address source.
pub(in super::super) fn known_address_provenance(
    function: &Function,
    blocks: &HashMap<BlockId, &BasicBlock>,
) -> HashSet<ValueId> {
    let incoming_args = incoming_arguments(function, blocks);
    let known = values_proven_on_every_edge(function, &incoming_args);
    values_reached_from_addresses(function, &incoming_args, &known)
}

fn origin(op: &Op) -> Origin {
    match &op.kind {
        OpKind::Alloc { .. } => Origin::Address,
        OpKind::LoadArg { .. } if op.results.iter().all(|(_, ty)| *ty == Ty::Address) => {
            Origin::Address
        }
        OpKind::Move { value }
        | OpKind::TypeHint { value, .. }
        | OpKind::Convert {
            op: Convert::AddressToWord | Convert::WordToAddress,
            value,
        } => Origin::Copy(*value),
        OpKind::Const { .. }
        | OpKind::Load { .. }
        | OpKind::Store { .. }
        | OpKind::LoadField { .. }
        | OpKind::StoreField { .. }
        | OpKind::LoadCapture { .. }
        | OpKind::LoadFunctionObject
        | OpKind::LoadArg { .. }
        | OpKind::Call { .. }
        | OpKind::CallIndirect { .. }
        | OpKind::MakeClosure { .. }
        | OpKind::MakeValueCell { .. }
        | OpKind::CallClosure { .. }
        | OpKind::Builtin { .. }
        | OpKind::Prim { .. }
        | OpKind::Compare { .. }
        | OpKind::Convert { .. }
        | OpKind::SetMultipleValues { .. }
        | OpKind::Safepoint
        | OpKind::EnterHandler { .. }
        | OpKind::LeaveHandler { .. } => Origin::Unproven,
    }
}

fn parameter_value(index: usize) -> ValueId {
    ValueId(u32::try_from(index).unwrap_or(u32::MAX))
}

/// Lists the arguments of every edge into a block; edges from operations and handlers pass none.
fn incoming_arguments(
    function: &Function,
    blocks: &HashMap<BlockId, &BasicBlock>,
) -> HashMap<BlockId, Vec<Vec<ValueId>>> {
    let mut incoming = HashMap::<BlockId, Vec<Vec<ValueId>>>::new();
    for block in &function.blocks {
        for (target, args) in verify_detail::successor_edges(&block.terminator) {
            if blocks.contains_key(&target) {
                incoming.entry(target).or_default().push(args);
            }
        }
        for target in block.ops.iter().flat_map(verify_detail::op_successors) {
            if blocks.contains_key(&target) {
                incoming.entry(target).or_default().push(Vec::new());
            }
        }
    }
    for region in &function.handler_regions {
        for protected in &region.protected {
            if blocks.contains_key(protected) {
                incoming.entry(region.handler).or_default().push(Vec::new());
                if let Some(cleanup) = region.cleanup {
                    incoming.entry(cleanup).or_default().push(Vec::new());
                }
            }
        }
    }
    incoming
}

/// Starts from every value and removes those with an unproven definition, then their copies.
fn values_proven_on_every_edge(
    function: &Function,
    incoming_args: &HashMap<BlockId, Vec<Vec<ValueId>>>,
) -> HashSet<ValueId> {
    let mut known = (0..function.params.len())
        .map(parameter_value)
        .collect::<HashSet<_>>();
    for block in &function.blocks {
        known.extend(block.params.iter().map(|parameter| parameter.value));
        known.extend(
            block
                .ops
                .iter()
                .flat_map(|op| &op.results)
                .filter(|(_, ty)| *ty != Ty::Bool && *ty != Ty::Unit)
                .map(|(value, _)| *value),
        );
    }

    let mut unproven = function
        .params
        .iter()
        .enumerate()
        .filter(|(_, parameter)| parameter.ty != Ty::Address)
        .map(|(index, _)| parameter_value(index))
        .collect::<Vec<_>>();
    let mut copies = HashMap::<ValueId, Vec<ValueId>>::new();
    let mut copy = |source: ValueId, value: ValueId, unproven: &mut Vec<ValueId>| {
        if known.contains(&source) {
            copies.entry(source).or_default().push(value);
        } else {
            unproven.push(value);
        }
    };
    for block in &function.blocks {
        let edges = incoming_args
            .get(&block.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let edges_match =
            !edges.is_empty() && edges.iter().all(|args| args.len() == block.params.len());
        for (index, parameter) in block.params.iter().enumerate() {
            if parameter.ty == Ty::Address {
                continue;
            }
            if !edges_match {
                unproven.push(parameter.value);
                continue;
            }
            for source in edges.iter().filter_map(|args| args.get(index)) {
                copy(*source, parameter.value, &mut unproven);
            }
        }
        for op in &block.ops {
            for (value, _) in &op.results {
                match origin(op) {
                    Origin::Address => {}
                    Origin::Copy(source) => copy(source, *value, &mut unproven),
                    Origin::Unproven => unproven.push(*value),
                }
            }
        }
    }

    while let Some(value) = unproven.pop() {
        if known.remove(&value) {
            unproven.extend(copies.remove(&value).unwrap_or_default());
        }
    }
    known
}

/// Starts from typed addresses and adds each known value once all of its sources are present.
///
/// A value that is copied around a cycle needs itself as a source and therefore stays out.
fn values_reached_from_addresses(
    function: &Function,
    incoming_args: &HashMap<BlockId, Vec<Vec<ValueId>>>,
    known: &HashSet<ValueId>,
) -> HashSet<ValueId> {
    let mut reached = function
        .params
        .iter()
        .enumerate()
        .filter(|(_, parameter)| parameter.ty == Ty::Address)
        .map(|(index, _)| parameter_value(index))
        .collect::<HashSet<_>>();
    let mut sources = HashMap::<ValueId, Vec<ValueId>>::new();
    for block in &function.blocks {
        let edges = incoming_args.get(&block.id);
        for (index, parameter) in block.params.iter().enumerate() {
            if parameter.ty == Ty::Address {
                reached.insert(parameter.value);
            } else if let Some(edges) = edges {
                sources.insert(
                    parameter.value,
                    edges
                        .iter()
                        .filter_map(|args| args.get(index).copied())
                        .collect(),
                );
            }
        }
        for op in &block.ops {
            for (value, _) in &op.results {
                match origin(op) {
                    Origin::Address => {
                        reached.insert(*value);
                    }
                    Origin::Copy(source) => {
                        sources.insert(*value, vec![source]);
                    }
                    Origin::Unproven => {}
                }
            }
        }
    }

    let mut missing = HashMap::<ValueId, usize>::new();
    let mut copies = HashMap::<ValueId, Vec<ValueId>>::new();
    for (value, sources) in &sources {
        if known.contains(value) {
            missing.insert(*value, sources.len());
            for source in sources {
                copies.entry(*source).or_default().push(*value);
            }
        }
    }
    let mut pending = reached.iter().copied().collect::<Vec<_>>();
    while let Some(source) = pending.pop() {
        for value in copies.remove(&source).unwrap_or_default() {
            if let Some(missing) = missing.get_mut(&value) {
                *missing = missing.saturating_sub(1);
                if *missing == 0 && reached.insert(value) {
                    pending.push(value);
                }
            }
        }
    }
    reached.retain(|value| known.contains(value));
    reached
}
