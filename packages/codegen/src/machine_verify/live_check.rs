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
    /// The first op of each block that writes each value, by block index.
    written: Vec<HashMap<ValueId, usize>>,
    /// The positions at which each value is written.
    writes: HashMap<ValueId, Vec<u32>>,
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
        let written = function
            .blocks
            .iter()
            .map(|block| {
                let mut written = HashMap::new();
                for (at, op) in block.ops.iter().enumerate() {
                    for (result, _) in &op.results {
                        written.entry(*result).or_insert(at);
                    }
                }
                written
            })
            .collect();
        let writes = Self::writes(function, &starts);
        Self {
            function,
            starts,
            predecessors,
            written,
            writes,
        }
    }

    fn writes(function: &Function, starts: &[u32]) -> HashMap<ValueId, Vec<u32>> {
        let mut params = HashMap::<BlockId, Vec<ValueId>>::new();
        for block in &function.blocks {
            params
                .entry(block.id)
                .or_default()
                .extend(block.params.iter().map(|param| param.value));
        }
        let mut writes = HashMap::<ValueId, Vec<u32>>::new();
        let mut write = |value: ValueId, position: u32| {
            writes.entry(value).or_default().push(position);
        };
        for value in (0u32..).take(function.params.len()) {
            write(ValueId(value), 0);
        }
        for (block, &start) in function.blocks.iter().zip(starts) {
            for param in &block.params {
                write(param.value, start);
            }
            for (index, op) in block.ops.iter().enumerate() {
                if let Ok(index) = u32::try_from(index) {
                    for (result, _) in &op.results {
                        write(*result, start.saturating_add(index));
                    }
                }
            }
            let end = start.saturating_add(u32::try_from(block.ops.len()).unwrap_or(u32::MAX));
            // Any call in a protected block can leave for the handler, which
            // copies its params one by one while their sources are still read.
            for region in &function.handler_regions {
                if region.protected.contains(&block.id) {
                    for &value in params.get(&region.handler).into_iter().flatten() {
                        write(value, start);
                        write(value, end);
                    }
                }
            }
            // A branch or switch writes params before choosing a successor,
            // where a value only another successor reads is still live. A
            // jump's writes are covered by liveness at its target.
            if matches!(block.terminator, Terminator::Jump { .. }) {
                continue;
            }
            for target in crate::regalloc::successors(&block.terminator) {
                for &value in params.get(&target).into_iter().flatten() {
                    write(value, end);
                }
            }
        }
        writes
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

    /// The positions before which `value` holds something that is read later,
    /// as at most one inclusive range per block.
    fn live_ranges(&self, value: ValueId, reads: &[Read]) -> Vec<(u32, u32)> {
        // Per block: its first position, its first live op, and its last.
        let mut blocks = HashMap::<usize, (u32, usize, usize)>::new();
        let mut entered = HashSet::new();
        let mut pending = reads.to_vec();
        while let Some(Read { block, index }) = pending.pop() {
            let (Some(source), Some(written), Some(&start)) = (
                self.function.blocks.get(block),
                self.written.get(block),
                self.starts.get(block),
            ) else {
                continue;
            };
            let written = written.get(&value).copied();
            let first = written.map_or(0, |at| at.saturating_add(1));
            let (_, _, last) = blocks.entry(block).or_insert((start, first, 0));
            *last = (*last).max(index.min(source.ops.len()));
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
        blocks
            .into_values()
            .filter(|&(_, first, last)| first <= last)
            .map(|(start, first, last)| {
                let position = |at| start.saturating_add(u32::try_from(at).unwrap_or(u32::MAX));
                (position(first), position(last))
            })
            .collect()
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

/// The positions of the ascending `sorted` that lie in the inclusive range.
fn within(sorted: &[u32], (first, last): (u32, u32)) -> impl Iterator<Item = &u32> {
    let from = sorted.partition_point(|&position| position < first);
    sorted
        .iter()
        .skip(from)
        .take_while(move |&&position| position <= last)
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
            .map(|reads| flow.live_ranges(value, reads))
            .unwrap_or_default();
        let inside = |position: &u32| (interval.start..=interval.end).contains(position);
        if !live
            .iter()
            .all(|(first, last)| inside(first) && inside(last))
            || !flow.writes.get(&value).into_iter().flatten().all(inside)
        {
            return Err(MachineVerificationError::IntervalMismatch);
        }
        if matches!(locations.get(&value), Some(Location::Register(_)))
            && live
                .iter()
                .any(|&range| within(&calls, range).next().is_some())
        {
            return Err(MachineVerificationError::LocationMismatch);
        }
        if interval.ty == Ty::Word
            && live.iter().any(|&range| {
                within(&safepoints, range).any(|position| {
                    !roots
                        .get(position)
                        .is_some_and(|values| values.contains(&value))
                })
            })
        {
            return Err(MachineVerificationError::SafepointMismatch);
        }
    }
    Ok(())
}
