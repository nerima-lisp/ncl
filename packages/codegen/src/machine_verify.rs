use crate::{Allocation, AllocationTarget, CodegenError, FrameLayout, Location, allocate};
use ncl_ir::{Function, Ty, ValueId, VerifyError};
use std::collections::{HashMap, HashSet};

mod live_check;
#[cfg(test)]
pub use live_check::verify_live_values;
mod machine_function;
pub use machine_function::{verify_machine_function, verify_safepoint_map};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SafepointInstruction {
    Call,
    LoopBackedge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SafepointSite {
    pub start_offset: u32,
    pub end_offset: u32,
    pub instruction: SafepointInstruction,
}

impl SafepointSite {
    pub const fn call(start_offset: u32, end_offset: u32) -> Self {
        Self {
            start_offset,
            end_offset,
            instruction: SafepointInstruction::Call,
        }
    }

    pub const fn loop_backedge(start_offset: u32, end_offset: u32) -> Self {
        Self {
            start_offset,
            end_offset,
            instruction: SafepointInstruction::LoopBackedge,
        }
    }
}

pub fn verify_safepoint_sites(
    target: AllocationTarget,
    code: &[u8],
    maps: &[crate::SafepointMap],
    sites: &[SafepointSite],
) -> Result<(), CodegenError> {
    let mismatch =
        || CodegenError::MachineVerification(MachineVerificationError::MachineSafepointPcMismatch);
    if maps.len() != sites.len() {
        return Err(mismatch());
    }
    for (map, site) in maps.iter().zip(sites) {
        let expected_instruction = match (
            map.map_flags & crate::FLAG_LOOP_BACKEDGE != 0,
            map.map_flags & (crate::FLAG_CALL | crate::FLAG_ALLOCATION_SLOW) != 0,
        ) {
            (true, false) => SafepointInstruction::LoopBackedge,
            (false, true) => SafepointInstruction::Call,
            (false, false) | (true, true) => return Err(mismatch()),
        };
        let start = usize::try_from(site.start_offset).map_err(|_| mismatch())?;
        let end = usize::try_from(site.end_offset).map_err(|_| mismatch())?;
        if site.instruction != expected_instruction
            || map.pc_offset != site.end_offset
            || start >= end
            || end > code.len()
        {
            return Err(mismatch());
        }
        let Some(bytes) = code.get(start..end) else {
            return Err(mismatch());
        };
        let valid_instruction = match (target, expected_instruction) {
            (AllocationTarget::X86_64, SafepointInstruction::Call) => bytes == [0x41, 0xff, 0xd3],
            (AllocationTarget::X86_64, SafepointInstruction::LoopBackedge) => {
                bytes.len() == 5 && bytes.first() == Some(&0xe9)
            }
            (AllocationTarget::AArch64, SafepointInstruction::Call) => {
                bytes == [0x20, 0x02, 0x3f, 0xd6]
            }
            (AllocationTarget::AArch64, SafepointInstruction::LoopBackedge) => bytes
                .try_into()
                .map(u32::from_le_bytes)
                .is_ok_and(|instruction| instruction & 0xfc00_0000 == 0x1400_0000),
        };
        if !valid_instruction {
            return Err(mismatch());
        }
    }
    Ok(())
}

/// A structural failure found in allocated machine state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MachineVerificationError {
    /// The input IR contains a non-warning verifier error.
    InvalidIr(Vec<VerifyError>),
    /// Recomputed live intervals do not match the supplied allocation.
    IntervalMismatch,
    /// Recomputed locations or spill count do not match the supplied allocation.
    LocationMismatch,
    /// Safepoint roots do not match the recomputed allocation.
    SafepointMismatch,
    /// Frame areas or their allocation bases do not match the target layout.
    FrameMismatch,
    /// The fixed-slot table does not cover the IR definitions within its frame area.
    MachineSlotMismatch,
    /// The lowered blocks or their retained operations do not match the IR function.
    MachineStructureMismatch,
    /// A generated safepoint map does not match the frame and machine slots.
    MachineSafepointMismatch,
    /// A block or safepoint program counter is outside the encoded function.
    MachineCodeBoundsMismatch,
    /// A safepoint map PC does not follow its captured target instruction.
    MachineSafepointPcMismatch,
}

impl core::fmt::Display for MachineVerificationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "machine verification failed: {self:?}")
    }
}

impl std::error::Error for MachineVerificationError {}

pub fn verify_allocation(
    function: &Function,
    target: AllocationTarget,
    allocation: &Allocation,
    frame: FrameLayout,
    outgoing_words: u32,
    callee_saved_base: Option<u32>,
) -> Result<(), CodegenError> {
    verify_ir(function)?;
    verify_recomputed_allocation(function, target, allocation)?;
    live_check::verify_live_values(function, allocation)?;
    let areas = frame_areas(function, target, allocation.spill_words)?;
    verify_frame_layout(
        target,
        allocation,
        frame,
        outgoing_words,
        callee_saved_base,
        areas,
    )?;
    verify_safepoint_maps(function, allocation, frame)?;
    Ok(())
}

pub fn verify_ir(function: &Function) -> Result<(), MachineVerificationError> {
    if let Err(errors) = ncl_ir::verify(function) {
        let errors = errors
            .into_iter()
            .filter(|error| !matches!(error, VerifyError::SafepointWarning(_)))
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            return Err(MachineVerificationError::InvalidIr(errors));
        }
    }
    Ok(())
}

fn verify_recomputed_allocation(
    function: &Function,
    target: AllocationTarget,
    allocation: &Allocation,
) -> Result<(), MachineVerificationError> {
    let mut expected = allocate(function, target);
    expected.incoming_args_base = allocation.incoming_args_base;
    expected.outgoing_base = allocation.outgoing_base;
    if expected.intervals != allocation.intervals {
        return Err(MachineVerificationError::IntervalMismatch);
    }
    if !valid_locations(allocation, target) {
        return Err(MachineVerificationError::LocationMismatch);
    }
    if expected.locations != allocation.locations || expected.spill_words != allocation.spill_words
    {
        return Err(MachineVerificationError::LocationMismatch);
    }
    if expected.safepoint_registers != allocation.safepoint_registers
        || expected.safepoint_values != allocation.safepoint_values
    {
        return Err(MachineVerificationError::SafepointMismatch);
    }
    Ok(())
}

/// The words of a native frame body, in order: spills, the incoming argument
/// registers of a generated lambda, outgoing arguments, and callee-saved
/// registers.
#[derive(Clone, Copy)]
struct FrameAreas {
    callee_saved: u32,
    incoming_base: Option<u32>,
    outgoing_base: u32,
}

fn frame_areas(
    function: &Function,
    target: AllocationTarget,
    spill_words: u32,
) -> Result<FrameAreas, MachineVerificationError> {
    let generated_lambda = function
        .params
        .first()
        .is_some_and(|parameter| parameter.name == "argc");
    let incoming = if generated_lambda { 5 } else { 0 };
    Ok(FrameAreas {
        callee_saved: match target {
            AllocationTarget::X86_64 => 5,
            AllocationTarget::AArch64 => 0,
        },
        incoming_base: generated_lambda.then_some(spill_words),
        outgoing_base: spill_words
            .checked_add(incoming)
            .ok_or(MachineVerificationError::FrameMismatch)?,
    })
}

fn verify_frame_layout(
    target: AllocationTarget,
    allocation: &Allocation,
    frame: FrameLayout,
    outgoing_words: u32,
    callee_saved_base: Option<u32>,
    areas: FrameAreas,
) -> Result<(), MachineVerificationError> {
    let locals = areas
        .outgoing_base
        .checked_add(areas.callee_saved)
        .ok_or(MachineVerificationError::FrameMismatch)?;
    let expected_callee_base = if target == AllocationTarget::X86_64 {
        Some(
            areas
                .outgoing_base
                .checked_add(outgoing_words)
                .ok_or(MachineVerificationError::FrameMismatch)?,
        )
    } else {
        None
    };
    let allocation_incoming_args_base = allocation.incoming_args_base;
    let expected_incoming_args_base = areas.incoming_base;
    if allocation_incoming_args_base != expected_incoming_args_base
        || allocation.outgoing_base != areas.outgoing_base
        || callee_saved_base != expected_callee_base
    {
        return Err(MachineVerificationError::FrameMismatch);
    }
    let expected_frame = FrameLayout::new(0, locals, outgoing_words)
        .map_err(|_| MachineVerificationError::FrameMismatch)?;
    if frame != expected_frame {
        return Err(MachineVerificationError::FrameMismatch);
    }
    Ok(())
}

fn verify_safepoint_maps(
    function: &Function,
    allocation: &Allocation,
    frame: FrameLayout,
) -> Result<(), MachineVerificationError> {
    let first_spill_slot = crate::FRAME_HEADER_WORDS;
    let end_spill_slot = first_spill_slot
        .checked_add(allocation.spill_words)
        .ok_or(MachineVerificationError::FrameMismatch)?;
    let locations = location_index(allocation);
    let roots = RootIndex::new(allocation);
    for position in safepoint_positions(function) {
        let (registers, roots) = root_locations_at_indexed(
            allocation,
            &roots,
            |value| locations.get(&value).copied(),
            position,
        );
        if allocation.safepoint_registers.get(&position) != Some(&registers)
            || roots.iter().any(|slot| {
                *slot < first_spill_slot || *slot >= end_spill_slot || *slot >= frame.frame_words
            })
        {
            return Err(MachineVerificationError::SafepointMismatch);
        }
    }
    Ok(())
}

fn valid_locations(allocation: &Allocation, target: AllocationTarget) -> bool {
    let registers = crate::regalloc::allocatable_registers(target);
    if allocation.locations.len() != allocation.intervals.len() {
        return false;
    }
    let mut intervals = HashMap::new();
    for interval in &allocation.intervals {
        intervals.entry(interval.value).or_insert(interval);
    }
    let mut values = HashSet::new();
    let mut occupied = Vec::with_capacity(allocation.locations.len());
    for (value, location) in &allocation.locations {
        if !values.insert(*value) {
            return false;
        }
        let Some(interval) = intervals.get(value) else {
            return false;
        };
        let place = match location {
            Location::Register(register)
                if !registers.contains(register)
                    || interval.crosses_call
                    || interval.crosses_safepoint
                    || interval.crosses_handler =>
            {
                return false;
            }
            Location::Spill(spill) if *spill >= allocation.spill_words => return false,
            Location::Register(register) => (false, u32::from(*register)),
            Location::Spill(spill) => (true, *spill),
        };
        let holds_words = matches!(location, Location::Spill(_)) && interval.ty == Ty::Word;
        occupied.push((place, interval.start, interval.end, holds_words));
    }
    // Ordered by location and then start, any two intervals that overlap in one
    // location include a pair of neighbours that do. A spill slot must also
    // keep to one kind, so that a stale map never makes a raw value a root.
    occupied.sort_unstable();
    occupied.iter().zip(occupied.iter().skip(1)).all(
        |(&(place, _, end, words), &(next_place, next_start, _, next_words))| {
            place != next_place || (end < next_start && words == next_words)
        },
    )
}

pub struct RootIndex {
    words: HashSet<ValueId>,
    locations: HashMap<ValueId, Location>,
}

impl RootIndex {
    pub(crate) fn new(allocation: &Allocation) -> Self {
        let words = allocation
            .intervals
            .iter()
            .filter(|interval| interval.ty == Ty::Word)
            .map(|interval| interval.value)
            .collect();
        let mut locations = location_index(allocation);
        for (value, location) in &mut locations {
            if let Some(indexed) = allocation.indexed_location(*value) {
                *location = indexed;
            }
        }
        Self { words, locations }
    }
}

pub fn root_locations_at(
    allocation: &Allocation,
    roots: &RootIndex,
    position: u32,
) -> (Vec<u16>, Vec<u32>) {
    root_locations_at_indexed(
        allocation,
        roots,
        |value| roots.locations.get(&value).copied(),
        position,
    )
}

fn location_index(allocation: &Allocation) -> HashMap<ValueId, Location> {
    let mut locations = HashMap::new();
    for &(value, location) in &allocation.locations {
        locations.entry(value).or_insert(location);
    }
    locations
}

fn root_locations_at_indexed(
    allocation: &Allocation,
    roots: &RootIndex,
    location: impl Fn(ValueId) -> Option<Location>,
    position: u32,
) -> (Vec<u16>, Vec<u32>) {
    let mut registers = Vec::new();
    let mut slots = Vec::new();
    for value in allocation
        .safepoint_values
        .get(&position)
        .into_iter()
        .flatten()
    {
        if !roots.words.contains(value) {
            continue;
        }
        match location(*value) {
            Some(Location::Register(register)) => registers.push(register),
            Some(Location::Spill(spill)) => {
                slots.extend(spill.checked_add(crate::FRAME_HEADER_WORDS));
            }
            None => {}
        }
    }
    registers.sort_unstable();
    registers.dedup();
    slots.sort_unstable();
    slots.dedup();
    (registers, slots)
}

fn safepoint_positions(function: &Function) -> HashSet<u32> {
    let mut positions = HashSet::new();
    let mut position = 0u32;
    for block in &function.blocks {
        for op in &block.ops {
            if crate::regalloc::is_safepoint(&op.kind) {
                positions.insert(position);
            }
            position = position.saturating_add(1);
        }
        if matches!(block.terminator, ncl_ir::Terminator::CallReturn { .. })
            || matches!(block.terminator, ncl_ir::Terminator::Jump { target, .. } if target == block.id)
        {
            positions.insert(position);
        }
        position = position.saturating_add(1);
    }
    positions
}

#[cfg(test)]
mod location_index_tests;
