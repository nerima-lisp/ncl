//! Target-independent linear-scan allocation for the native backends.

#![expect(
    missing_docs,
    reason = "Allocation records are compiler-internal reports; their typed fields carry the contract used by code generation."
)]

use crate::SafepointMap;
use ncl_ir::{Function, OpKind, Terminator, Ty, ValueId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[path = "regalloc_liveness.rs"]
mod liveness;
pub use liveness::successors;

#[path = "regalloc_calls.rs"]
mod regalloc_calls;
pub use regalloc_calls::{is_call, is_safepoint};

/// The target register classes used by the phase 1b allocator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllocationTarget {
    X86_64,
    AArch64,
}

/// A value location after allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Location {
    Register(u16),
    Spill(u32),
}

/// The inclusive span, in linearized IR order, of the positions at which a value
/// is written or live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveInterval {
    pub value: ValueId,
    pub start: u32,
    pub end: u32,
    pub ty: Ty,
    pub crosses_call: bool,
    pub crosses_safepoint: bool,
    pub crosses_handler: bool,
}

/// Result of allocating one IR function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Allocation {
    pub intervals: Vec<LiveInterval>,
    pub locations: Vec<(ValueId, Location)>,
    pub spill_words: u32,
    pub safepoint_registers: BTreeMap<u32, Vec<u16>>,
    /// The values live at each safepoint; an interval may also span positions
    /// at which its value is not yet written, so roots come from here.
    pub safepoint_values: BTreeMap<u32, Vec<ValueId>>,
    pub outgoing_base: u32,
    pub incoming_args_base: Option<u32>,
}

impl Allocation {
    #[must_use]
    pub fn location(&self, value: ValueId) -> Option<Location> {
        self.locations
            .iter()
            .find(|(id, _)| *id == value)
            .map(|(_, location)| *location)
    }

    /// Builds precise register roots for a safepoint position.
    ///
    /// # Errors
    ///
    /// Returns the map error when a register id cannot be represented.
    pub fn register_mask(&self, position: u32) -> Result<u16, crate::MapError> {
        let registers = self
            .safepoint_registers
            .get(&position)
            .map_or(&[][..], Vec::as_slice);
        SafepointMap::build_register_mask(registers)
    }
}

/// The facts about each value that decide where it can be kept.
#[derive(Default)]
struct Ranges {
    spans: HashMap<ValueId, (u32, u32)>,
    across_calls: HashSet<ValueId>,
    across_safepoints: HashSet<ValueId>,
    safepoint_values: BTreeMap<u32, Vec<ValueId>>,
}

impl Ranges {
    fn touch(&mut self, value: ValueId, position: u32) {
        let span = self.spans.entry(value).or_insert((position, position));
        span.0 = span.0.min(position);
        span.1 = span.1.max(position);
    }
}

fn ranges(function: &Function, liveness: &liveness::Liveness) -> Ranges {
    let params = function
        .blocks
        .iter()
        .map(|block| (block.id, block.params.as_slice()))
        .collect::<HashMap<_, _>>();
    let mut ranges = Ranges::default();
    for index in 0..function.params.len() {
        if let Ok(value) = u32::try_from(index) {
            ranges.touch(ValueId(value), 0);
        }
    }
    let mut start = 0u32;
    for (index, block) in function.blocks.iter().enumerate() {
        let end = block
            .ops
            .iter()
            .fold(start, |position, _| position.saturating_add(1));
        for param in &block.params {
            ranges.touch(param.value, start);
        }
        for value in liveness.live_in.get(index).into_iter().flatten() {
            ranges.touch(*value, start);
        }
        // A non-local exit writes the handler's params from inside this block.
        for param in liveness::exit_params(function, block.id) {
            ranges.touch(param, start);
            ranges.touch(param, end);
        }
        let mut live = liveness.live_out.get(index).cloned().unwrap_or_default();
        let mut operands = Vec::new();
        operands_of_terminator(&block.terminator, &mut operands);
        live.extend(operands);
        for value in &live {
            ranges.touch(*value, end);
        }
        // A branch or switch writes params before choosing its successor. A
        // jump has one successor, so whatever outlives its moves is live into
        // that block and already overlaps the params, which lets them reuse
        // the locations of arguments that die here.
        if !matches!(block.terminator, Terminator::Jump { .. }) {
            for target in liveness::successors(&block.terminator) {
                for param in params.get(&target).copied().into_iter().flatten() {
                    ranges.touch(param.value, end);
                }
            }
        }
        if matches!(
            block.terminator,
            Terminator::CallReturn { .. } | Terminator::TailCall { .. }
        ) {
            ranges.across_calls.extend(live.iter().copied());
        }
        if matches!(block.terminator, Terminator::CallReturn { .. }) {
            ranges
                .safepoint_values
                .insert(end, live.iter().copied().collect());
        }
        if matches!(block.terminator, Terminator::Jump { target, .. } if target == block.id) {
            let mut values = live.clone();
            values.extend(block.params.iter().map(|param| param.value));
            ranges
                .safepoint_values
                .insert(end, values.into_iter().collect());
        }
        let mut position = end;
        for op in block.ops.iter().rev() {
            position = position.saturating_sub(1);
            for (value, _) in &op.results {
                ranges.touch(*value, position);
            }
            liveness::step_back(&mut live, op, &function.handler_regions);
            let mut operands = Vec::new();
            operands_of_op(&op.kind, &mut operands);
            for value in operands {
                ranges.touch(value, position);
            }
            if is_call(&op.kind) {
                ranges.across_calls.extend(live.iter().copied());
            }
            if matches!(op.kind, OpKind::Safepoint | OpKind::Alloc { .. }) {
                ranges.across_safepoints.extend(live.iter().copied());
            }
            if is_safepoint(&op.kind) {
                ranges
                    .safepoint_values
                    .insert(position, live.iter().copied().collect());
            }
        }
        start = end.saturating_add(1);
    }
    ranges
}

/// Computes intervals and performs linear-scan allocation without external crates.
#[must_use]
pub fn allocate(function: &Function, target: AllocationTarget) -> Allocation {
    let mut definitions = HashMap::<ValueId, Ty>::new();
    let mut results_across_internal_calls = HashSet::new();
    for (index, parameter) in function.params.iter().enumerate() {
        if let Ok(value) = u32::try_from(index) {
            definitions.insert(ValueId(value), parameter.ty);
        }
    }
    for block in &function.blocks {
        for param in &block.params {
            definitions.insert(param.value, param.ty);
        }
        for op in &block.ops {
            for (value, ty) in &op.results {
                definitions.insert(*value, *ty);
                if matches!(&op.kind, OpKind::MakeClosure { captures, .. } if !captures.is_empty())
                {
                    results_across_internal_calls.insert(*value);
                }
            }
        }
    }

    let liveness = liveness::analyze(function);
    let ranges = ranges(function, &liveness);

    let mut intervals = definitions
        .into_iter()
        .map(|(value, ty)| {
            let (start, end) = ranges.spans.get(&value).copied().unwrap_or_default();
            LiveInterval {
                value,
                start,
                end,
                ty,
                crosses_call: results_across_internal_calls.contains(&value)
                    || ranges.across_calls.contains(&value),
                crosses_safepoint: ranges.across_safepoints.contains(&value),
                crosses_handler: liveness.handler_values.contains(&value),
            }
        })
        .collect::<Vec<_>>();
    intervals.sort_by_key(|interval| (interval.start, interval.end, interval.value));

    let registers = allocatable_registers(target);
    let mut active = Vec::<(LiveInterval, u16)>::new();
    let mut locations = Vec::new();
    let mut next_spill = 0u32;
    for interval in intervals.iter().copied() {
        active.retain(|(old, _)| old.end >= interval.start);
        let occupied = active
            .iter()
            .map(|(_, register)| *register)
            .collect::<BTreeSet<_>>();
        // x86-64 callee-saved registers are conservatively pinned by the
        // runtime snapshot, so movable values must live in frame slots across
        // safepoints where the collector can write the forwarded word back.
        let location =
            if interval.crosses_handler || interval.crosses_call || interval.crosses_safepoint {
                let slot = next_spill;
                next_spill = next_spill.saturating_add(1);
                Location::Spill(slot)
            } else if let Some(register) = registers
                .iter()
                .copied()
                .find(|register| !occupied.contains(register))
            {
                active.push((interval, register));
                Location::Register(register)
            } else {
                let slot = next_spill;
                next_spill = next_spill.saturating_add(1);
                Location::Spill(slot)
            };
        locations.push((interval.value, location));
    }

    let mut allocation = Allocation {
        intervals,
        locations,
        spill_words: next_spill,
        safepoint_registers: BTreeMap::new(),
        safepoint_values: ranges.safepoint_values,
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let points = allocation
        .safepoint_values
        .keys()
        .copied()
        .collect::<Vec<_>>();
    for point in points {
        let (registers, _) = crate::machine_verify::root_locations_at(&allocation, point, 0);
        allocation.safepoint_registers.insert(point, registers);
    }
    allocation
}

pub const fn allocatable_registers(target: AllocationTarget) -> &'static [u16] {
    match target {
        AllocationTarget::X86_64 => &[11, 12, 13],
        AllocationTarget::AArch64 => &[6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    }
}

pub fn operands_of_op(kind: &OpKind, out: &mut Vec<ValueId>) {
    match kind {
        OpKind::Move { value }
        | OpKind::TypeHint { value, .. }
        | OpKind::Load { address: value }
        | OpKind::Convert { value, .. }
        | OpKind::MakeValueCell { value } => out.push(*value),
        OpKind::Store { address, value }
        | OpKind::StoreField {
            object: address,
            value,
            ..
        } => {
            out.extend([*address, *value]);
        }
        OpKind::LoadField { object, .. } => out.push(*object),
        OpKind::Call { function, args }
        | OpKind::CallIndirect {
            callee: function,
            args,
        } => {
            out.push(*function);
            out.extend(args);
        }
        OpKind::MakeClosure { entry, captures } => {
            out.push(*entry);
            out.extend(captures);
        }
        OpKind::CallClosure {
            closure,
            args,
            named_symbol,
        } => {
            out.push(*closure);
            if let Some(symbol) = named_symbol {
                out.push(*symbol);
            }
            out.extend(args);
        }
        OpKind::Builtin { args, .. } | OpKind::SetMultipleValues { values: args } => {
            out.extend(args);
        }
        OpKind::Prim { args, .. } => out.extend(args),
        OpKind::Compare { left, right, .. } => out.extend([*left, *right]),
        OpKind::LoadArg { index } => out.push(ValueId(u32::from(*index))),
        OpKind::LoadCapture { .. }
        | OpKind::LoadFunctionObject
        | OpKind::Const { .. }
        | OpKind::Alloc { .. }
        | OpKind::Safepoint
        | OpKind::EnterHandler { .. }
        | OpKind::LeaveHandler { .. } => {}
    }
}

pub fn operands_of_terminator(terminator: &Terminator, out: &mut Vec<ValueId>) {
    match terminator {
        Terminator::Jump { args, .. } => out.extend(args),
        Terminator::Branch {
            condition,
            then_args,
            else_args,
            ..
        } => {
            out.push(*condition);
            out.extend(then_args);
            out.extend(else_args);
        }
        Terminator::Switch {
            value,
            cases,
            default_args,
            ..
        } => {
            out.push(*value);
            for (_, _, args) in cases {
                out.extend(args);
            }
            out.extend(default_args);
        }
        Terminator::CallReturn { function, args } | Terminator::TailCall { function, args } => {
            out.push(*function);
            out.extend(args);
        }
        Terminator::Return { values } => out.extend(values),
        Terminator::Throw { condition } => out.push(*condition),
        Terminator::Unreachable => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{AllocationTarget, Location, allocate};
    use ncl_ir::{
        Constant, FunctionBuilder, FunctionId, HandlerKind, HandlerRegion, OpKind, Terminator, Ty,
        ValueId,
    };

    #[test]
    fn linear_scan_spills_when_live_values_exceed_registers() {
        let mut builder =
            FunctionBuilder::new(FunctionId(0), "pressure", Vec::new(), vec![Ty::Word]);
        let mut values = Vec::new();
        for index in 0u32..8 {
            builder.add_constant(Constant::Fixnum(i64::from(index)));
            values.push(
                match builder.push_op(
                    OpKind::Const {
                        result: ncl_ir::ConstantIndex(index),
                    },
                    &[Ty::Word],
                ) {
                    Ok(result) => result[0],
                    Err(_) => return,
                },
            );
        }
        if builder
            .terminate(Terminator::Return {
                values: values.clone(),
            })
            .is_err()
        {
            return;
        }
        let allocation = allocate(&builder.finish(), AllocationTarget::X86_64);
        assert!(allocation.spill_words > 0);
        assert!(
            allocation
                .locations
                .iter()
                .any(|(_, location)| matches!(location, Location::Register(_)))
        );
    }

    #[test]
    fn handler_crossing_values_are_spilled_and_not_register_roots() {
        let mut builder = FunctionBuilder::new(
            FunctionId(1),
            "handler-crossing",
            Vec::new(),
            vec![Ty::Word],
        );
        let constant = builder.add_constant(Constant::Fixnum(7));
        let value = builder
            .push_op(OpKind::Const { result: constant }, &[Ty::Word])
            .map_or(ValueId(0), |values| values[0]);
        builder.add_handler_region(HandlerRegion {
            id: ncl_ir::HandlerRegionId(0),
            kind: HandlerKind::UnwindProtect,
            protected: vec![ncl_ir::BlockId(0)],
            handler: ncl_ir::BlockId(0),
            cleanup: Some(ncl_ir::BlockId(0)),
            catch_tag: None,
            binding_targets: vec![value],
            depth: 0,
            parent: None,
        });
        assert!(builder.push_op(OpKind::Safepoint, &[]).is_ok());
        assert!(
            builder
                .terminate(Terminator::Return {
                    values: vec![value]
                })
                .is_ok()
        );

        let allocation = allocate(&builder.finish(), AllocationTarget::X86_64);
        let interval = allocation
            .intervals
            .iter()
            .find(|interval| interval.value == value);
        let Some(interval) = interval else {
            panic!("handler-crossing interval");
        };
        assert!(interval.crosses_handler);
        assert!(matches!(
            allocation.location(value),
            Some(Location::Spill(_))
        ));
        assert!(allocation.safepoint_registers.values().all(Vec::is_empty));
    }
}

#[cfg(test)]
#[path = "regalloc_load_arg_test.rs"]
mod load_arg_tests;

#[cfg(test)]
#[path = "regalloc_call_test.rs"]
mod call_tests;

#[cfg(test)]
#[path = "regalloc_liveness_test.rs"]
mod liveness_tests;
