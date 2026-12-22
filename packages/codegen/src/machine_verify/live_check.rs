//! Checks an allocation against liveness found independently of the allocator:
//! each value is followed backwards from its reads to the block that writes it.

use std::collections::{HashMap, HashSet};

use ncl_ir::{BlockId, Function, OpKind, Terminator, Ty, ValueId};

use super::{MachineVerificationError, location_index};
use crate::regalloc::{is_call, is_safepoint};
use crate::{Allocation, Location};

/// A read of a value: before the op at `index` of `block`. The terminator is
/// at `ops.len()`, and one past it means the value is live to the block's end.
#[derive(Clone, Copy)]
struct Read {
    block: usize,
    index: usize,
}

struct Flow<'a> {
    function: &'a Function,
    /// Position of the first op of each block.
    starts: Vec<u32>,
    predecessors: Vec<Vec<usize>>,
}

impl<'a> Flow<'a> {
    fn new(function: &'a Function) -> Self {
        let index = function
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.id, index))
            .collect::<HashMap<BlockId, usize>>();
        let mut starts = Vec::new();
        let mut next = 0u32;
        for block in &function.blocks {
            starts.push(next);
            let ops = u32::try_from(block.ops.len()).unwrap_or(u32::MAX);
            next = next.saturating_add(ops).saturating_add(1);
        }
        let mut predecessors = vec![Vec::new(); function.blocks.len()];
        let mut connect = |from: usize, to: BlockId| {
            if let Some(&to) = index.get(&to)
                && let Some(incoming) = predecessors.get_mut(to)
            {
                incoming.push(from);
            }
        };
        for (from, block) in function.blocks.iter().enumerate() {
            for target in crate::regalloc::successors(&block.terminator) {
                connect(from, target);
            }
            for region in &function.handler_regions {
                if region.protected.contains(&block.id) {
                    connect(from, region.handler);
                }
            }
        }
        Self {
            function,
            starts,
            predecessors,
        }
    }

    fn reads(&self) -> HashMap<ValueId, Vec<Read>> {
        let mut reads = HashMap::<ValueId, Vec<Read>>::new();
        for (block_index, block) in self.function.blocks.iter().enumerate() {
            let mut read = |value: ValueId, index: usize| {
                reads.entry(value).or_default().push(Read {
                    block: block_index,
                    index,
                });
            };
            for (index, op) in block.ops.iter().enumerate() {
                let mut operands = Vec::new();
                crate::regalloc::operands_of_op(&op.kind, &mut operands);
                for value in operands {
                    read(value, index);
                }
                if let OpKind::EnterHandler { region } = op.kind {
                    for entered in &self.function.handler_regions {
                        if entered.id == region {
                            for &value in entered.binding_targets.iter().chain(&entered.catch_tag) {
                                read(value, index);
                            }
                        }
                    }
                }
            }
            let mut operands = Vec::new();
            crate::regalloc::operands_of_terminator(&block.terminator, &mut operands);
            for value in operands {
                read(value, block.ops.len());
            }
            for region in &self.function.handler_regions {
                if region.protected.contains(&block.id) {
                    for &value in region.binding_targets.iter().chain(&region.catch_tag) {
                        read(value, block.ops.len().saturating_add(1));
                    }
                }
            }
        }
        reads
    }

    /// The positions before which `value` holds something that is read later.
    fn live_positions(&self, value: ValueId, reads: &[Read]) -> HashSet<u32> {
        let mut positions = HashSet::new();
        let mut entered = HashSet::new();
        let mut pending = reads.to_vec();
        while let Some(Read { block, index }) = pending.pop() {
            let (Some(source), Some(&start)) =
                (self.function.blocks.get(block), self.starts.get(block))
            else {
                continue;
            };
            let written = source
                .ops
                .iter()
                .position(|op| op.results.iter().any(|(result, _)| *result == value));
            let first = written.map_or(0, |at| at.saturating_add(1));
            let last = index.min(source.ops.len());
            for at in first..=last {
                if let Ok(at) = u32::try_from(at) {
                    positions.insert(start.saturating_add(at));
                }
            }
            let param = source.params.iter().any(|param| param.value == value);
            if written.is_some_and(|at| at < index) || param {
                continue;
            }
            for &from in self.predecessors.get(block).into_iter().flatten() {
                if entered.insert(from)
                    && let Some(predecessor) = self.function.blocks.get(from)
                {
                    pending.push(Read {
                        block: from,
                        index: predecessor.ops.len().saturating_add(1),
                    });
                }
            }
        }
        positions
    }

    /// The positions at which `value` is written.
    fn write_positions(&self, value: ValueId) -> Vec<u32> {
        let mut positions = Vec::new();
        if usize::try_from(value.0).is_ok_and(|index| index < self.function.params.len()) {
            positions.push(0);
        }
        for (block, &start) in self.function.blocks.iter().zip(&self.starts) {
            if block.params.iter().any(|param| param.value == value) {
                positions.push(start);
            }
            for (index, op) in block.ops.iter().enumerate() {
                if op.results.iter().any(|(result, _)| *result == value)
                    && let Ok(index) = u32::try_from(index)
                {
                    positions.push(start.saturating_add(index));
                }
            }
            // A branch or switch writes params before choosing a successor,
            // where a value only another successor reads is still live. A
            // jump's writes are covered by liveness at its target.
            if matches!(block.terminator, Terminator::Jump { .. }) {
                continue;
            }
            let end = start.saturating_add(u32::try_from(block.ops.len()).unwrap_or(u32::MAX));
            for target in crate::regalloc::successors(&block.terminator) {
                if self.function.blocks.iter().any(|candidate| {
                    candidate.id == target
                        && candidate.params.iter().any(|param| param.value == value)
                }) {
                    positions.push(end);
                }
            }
        }
        positions
    }

    /// Positions of the ops and terminators that call out, and of those that
    /// publish a safepoint map.
    fn boundaries(&self) -> (Vec<u32>, Vec<u32>) {
        let mut calls = Vec::new();
        let mut safepoints = Vec::new();
        for (block, &start) in self.function.blocks.iter().zip(&self.starts) {
            let mut position = start;
            for op in &block.ops {
                if is_call(&op.kind) || matches!(op.kind, OpKind::Safepoint | OpKind::Alloc { .. })
                {
                    calls.push(position);
                }
                if is_safepoint(&op.kind) {
                    safepoints.push(position);
                }
                position = position.saturating_add(1);
            }
            match block.terminator {
                Terminator::CallReturn { .. } => {
                    calls.push(position);
                    safepoints.push(position);
                }
                Terminator::TailCall { .. } => calls.push(position),
                Terminator::Jump { target, .. } if target == block.id => safepoints.push(position),
                Terminator::Jump { .. }
                | Terminator::Branch { .. }
                | Terminator::Switch { .. }
                | Terminator::Return { .. }
                | Terminator::Throw { .. }
                | Terminator::Unreachable => {}
            }
        }
        (calls, safepoints)
    }
}

/// Every value must keep its location for as long as it is live, must be out of
/// registers across a call, and must be a root at each safepoint it reaches.
/// Together with the disjointness of overlapping intervals, this keeps any two
/// values that are live at once in different locations.
pub fn verify_live_values(
    function: &Function,
    allocation: &Allocation,
) -> Result<(), MachineVerificationError> {
    let flow = Flow::new(function);
    let reads = flow.reads();
    let (calls, safepoints) = flow.boundaries();
    let locations = location_index(allocation);
    let roots = allocation
        .safepoint_values
        .iter()
        .map(|(&position, values)| (position, values.iter().copied().collect::<HashSet<_>>()))
        .collect::<HashMap<_, _>>();
    for interval in &allocation.intervals {
        let value = interval.value;
        let live = reads
            .get(&value)
            .map(|reads| flow.live_positions(value, reads))
            .unwrap_or_default();
        let inside = |position: &u32| (interval.start..=interval.end).contains(position);
        if !live.iter().all(inside) || !flow.write_positions(value).iter().all(inside) {
            return Err(MachineVerificationError::IntervalMismatch);
        }
        if matches!(locations.get(&value), Some(Location::Register(_)))
            && calls.iter().any(|call| live.contains(call))
        {
            return Err(MachineVerificationError::LocationMismatch);
        }
        if interval.ty == Ty::Word
            && safepoints.iter().any(|position| {
                live.contains(position)
                    && !roots
                        .get(position)
                        .is_some_and(|values| values.contains(&value))
            })
        {
            return Err(MachineVerificationError::SafepointMismatch);
        }
    }
    Ok(())
}
