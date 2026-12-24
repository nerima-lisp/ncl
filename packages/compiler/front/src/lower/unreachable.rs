//! Empties the blocks that no path from the entry reaches.
//!
//! Lowering goes on emitting after a transfer of control, because a later `go`
//! or handler may still reach what follows. Which blocks stay unreached is only
//! known once the function is complete, and `ncl_ir::verify` rejects a use in
//! such a block of a value defined outside it.

use std::collections::HashSet;

use ncl_ir::{BlockId, Constant, ConstantIndex, Function, Op, OpKind, Terminator, Ty, ValueId};

/// Replace the body of every unreached block with a `Throw` of `NIL`, and drop
/// the handler regions that protect no reached block.
pub(super) fn seal(function: &mut Function) {
    let reached = reached_blocks(function);
    if function
        .blocks
        .iter()
        .all(|block| reached.contains(&block.id))
    {
        return;
    }
    let nil = ConstantIndex(u32::try_from(function.constants.len()).unwrap_or(u32::MAX));
    function.constants.push(Constant::Nil);
    let mut next = first_unused_value(function);
    for block in &mut function.blocks {
        if reached.contains(&block.id) {
            continue;
        }
        let value = ValueId(next);
        next = next.saturating_add(1);
        block.ops = vec![Op {
            results: vec![(value, Ty::Word)],
            kind: OpKind::Const { result: nil },
            loc: None,
        }];
        block.terminator = Terminator::Throw { condition: value };
    }
    function
        .handler_regions
        .retain(|region| region.protected.iter().any(|block| reached.contains(block)));
}

fn reached_blocks(function: &Function) -> HashSet<BlockId> {
    let mut reached = HashSet::new();
    let mut pending = function
        .blocks
        .first()
        .map(|block| block.id)
        .into_iter()
        .collect::<Vec<_>>();
    while let Some(id) = pending.pop() {
        if !reached.insert(id) {
            continue;
        }
        if let Some(block) = function.blocks.iter().find(|block| block.id == id) {
            pending.extend(successors(&block.terminator));
        }
        pending.extend(
            function
                .handler_regions
                .iter()
                .filter(|region| region.protected.contains(&id))
                .map(|region| region.handler),
        );
    }
    reached
}

fn successors(terminator: &Terminator) -> Vec<BlockId> {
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
            .chain(std::iter::once(*default))
            .collect(),
        Terminator::CallReturn { .. }
        | Terminator::TailCall { .. }
        | Terminator::Return { .. }
        | Terminator::Throw { .. }
        | Terminator::Unreachable => Vec::new(),
    }
}

fn first_unused_value(function: &Function) -> u32 {
    let params = u32::try_from(function.params.len()).unwrap_or(u32::MAX);
    function
        .blocks
        .iter()
        .flat_map(|block| {
            block.params.iter().map(|parameter| parameter.value).chain(
                block
                    .ops
                    .iter()
                    .flat_map(|op| op.results.iter().map(|(value, _)| *value)),
            )
        })
        .map(|value| value.0.saturating_add(1))
        .max()
        .unwrap_or(0)
        .max(params)
}
