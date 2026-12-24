//! Intervals and roots of IR whose block order differs from its control flow.

use super::{Allocation, AllocationTarget, LiveInterval, allocate};
use crate::MachineVerificationError;
use crate::machine_verify::verify_live_values;
use ncl_ir::{
    BlockId, Constant, Function, FunctionBuilder, FunctionId, HandlerKind, HandlerRegion,
    HandlerRegionId, OpKind, Terminator, Ty, ValueId,
};

fn constant(builder: &mut FunctionBuilder) -> ValueId {
    let constant = builder.add_constant(Constant::T);
    builder
        .push_op(OpKind::Const { result: constant }, &[Ty::Word])
        .map_or(ValueId(u32::MAX), |values| values[0])
}

fn position_at(builder: &mut FunctionBuilder, block: BlockId) {
    assert!(builder.position_at(block).is_ok());
}

fn terminate(builder: &mut FunctionBuilder, terminator: Terminator) {
    assert!(builder.terminate(terminator).is_ok());
}

fn jump(target: BlockId) -> Terminator {
    Terminator::Jump {
        target,
        args: Vec::new(),
    }
}

fn interval(allocation: &Allocation, value: ValueId) -> LiveInterval {
    let found = allocation
        .intervals
        .iter()
        .find(|interval| interval.value == value);
    assert!(found.is_some(), "no interval for {value:?}");
    *found.unwrap_or(&allocation.intervals[0])
}

/// The block that reads two values is laid out before the block that writes
/// them: entry 0 jumps to block 2, which jumps back to block 1.
fn use_before_definition() -> (Function, ValueId, ValueId) {
    let mut builder =
        FunctionBuilder::new(FunctionId(0), "backwards", Vec::new(), vec![Ty::Word; 2]);
    let reader = builder.create_block(Vec::new());
    let writer = builder.create_block(Vec::new());
    position_at(&mut builder, BlockId(0));
    terminate(&mut builder, jump(writer));
    position_at(&mut builder, writer);
    let first = constant(&mut builder);
    let second = constant(&mut builder);
    terminate(&mut builder, jump(reader));
    position_at(&mut builder, reader);
    terminate(
        &mut builder,
        Terminator::Return {
            values: vec![first, second],
        },
    );
    (builder.finish(), first, second)
}

#[test]
fn a_value_read_in_an_earlier_block_keeps_its_own_location() {
    let (function, first, second) = use_before_definition();
    for target in [AllocationTarget::X86_64, AllocationTarget::AArch64] {
        let allocation = allocate(&function, target);
        // Positions: entry jump 0, reader terminator 1, writer ops 2 and 3.
        assert_eq!(interval(&allocation, first).start, 1);
        assert_eq!(interval(&allocation, first).end, 4);
        assert_ne!(allocation.location(first), allocation.location(second));
        assert_eq!(verify_live_values(&function, &allocation), Ok(()));
    }
}

#[test]
fn the_independent_check_rejects_an_interval_that_stops_at_the_last_listed_read() {
    let (function, first, _) = use_before_definition();
    let mut allocation = allocate(&function, AllocationTarget::AArch64);
    for interval in &mut allocation.intervals {
        if interval.value == first {
            interval.start = 2;
        }
    }
    assert_eq!(
        verify_live_values(&function, &allocation),
        Err(MachineVerificationError::IntervalMismatch)
    );
}

/// A loop whose header reads a value across a safepoint, laid out so that the
/// block entering the loop comes last.
#[test]
fn a_value_live_around_a_loop_is_a_root_only_once_written() {
    let mut builder = FunctionBuilder::new(FunctionId(1), "loop", Vec::new(), vec![Ty::Word]);
    let header = builder.create_block(Vec::new());
    let exit = builder.create_block(Vec::new());
    let setup = builder.create_block(Vec::new());
    position_at(&mut builder, BlockId(0));
    assert!(builder.push_op(OpKind::Safepoint, &[]).is_ok());
    terminate(&mut builder, jump(setup));
    position_at(&mut builder, setup);
    let value = constant(&mut builder);
    terminate(&mut builder, jump(header));
    position_at(&mut builder, header);
    assert!(builder.push_op(OpKind::Safepoint, &[]).is_ok());
    let again = constant(&mut builder);
    terminate(
        &mut builder,
        Terminator::Branch {
            condition: again,
            then_target: header,
            then_args: Vec::new(),
            else_target: exit,
            else_args: Vec::new(),
        },
    );
    position_at(&mut builder, exit);
    terminate(
        &mut builder,
        Terminator::Return {
            values: vec![value],
        },
    );
    let function = builder.finish();
    let allocation = allocate(&function, AllocationTarget::X86_64);
    assert!(interval(&allocation, value).crosses_safepoint);
    // Position 0 precedes the write; position 2 is the loop's safepoint.
    assert_eq!(allocation.safepoint_values.get(&0), Some(&Vec::new()));
    assert_eq!(allocation.safepoint_values.get(&2), Some(&vec![value]));
    assert_eq!(verify_live_values(&function, &allocation), Ok(()));

    let mut unrooted = allocation;
    unrooted.safepoint_values.insert(2, Vec::new());
    assert_eq!(
        verify_live_values(&function, &unrooted),
        Err(MachineVerificationError::SafepointMismatch)
    );
}

/// The handler reads a value that the protected block itself never reads.
#[test]
fn a_value_read_by_a_handler_is_spilled_across_the_protected_blocks() {
    let mut builder = FunctionBuilder::new(FunctionId(2), "handler", Vec::new(), vec![Ty::Word]);
    let handler = builder.create_block(Vec::new());
    let body = builder.create_block(Vec::new());
    position_at(&mut builder, BlockId(0));
    let value = constant(&mut builder);
    terminate(&mut builder, jump(body));
    position_at(&mut builder, handler);
    terminate(
        &mut builder,
        Terminator::Return {
            values: vec![value],
        },
    );
    position_at(&mut builder, body);
    assert!(builder.push_op(OpKind::Safepoint, &[]).is_ok());
    let other = constant(&mut builder);
    terminate(
        &mut builder,
        Terminator::Return {
            values: vec![other],
        },
    );
    builder.add_handler_region(HandlerRegion {
        id: HandlerRegionId(0),
        kind: HandlerKind::UnwindProtect,
        protected: vec![body],
        handler,
        cleanup: Some(handler),
        catch_tag: None,
        binding_targets: Vec::new(),
        depth: 0,
        parent: None,
    });
    let function = builder.finish();
    let allocation = allocate(&function, AllocationTarget::AArch64);
    assert!(interval(&allocation, value).crosses_handler);
    assert_ne!(allocation.location(value), allocation.location(other));
    assert_eq!(verify_live_values(&function, &allocation), Ok(()));

    let mut in_a_register = allocation;
    for (candidate, location) in &mut in_a_register.locations {
        if *candidate == value {
            *location = crate::Location::Register(6);
        }
    }
    assert_eq!(
        verify_live_values(&function, &in_a_register),
        Err(MachineVerificationError::LocationMismatch)
    );
}

/// A catch whose handler takes the exit's payload and three rebound values,
/// laid out after everything the protected block reads.
struct RebindingCatch {
    function: Function,
    sources: Vec<ValueId>,
    params: Vec<ValueId>,
}

fn rebinding_catch() -> RebindingCatch {
    let mut builder =
        FunctionBuilder::new(FunctionId(3), "rebinding", Vec::new(), vec![Ty::Word; 4]);
    let tag = constant(&mut builder);
    let sources = (0..3).map(|_| constant(&mut builder)).collect::<Vec<_>>();
    let region = HandlerRegionId(0);
    assert!(
        builder
            .push_op(OpKind::EnterHandler { region }, &[])
            .is_ok()
    );
    assert!(builder.push_op(OpKind::Safepoint, &[]).is_ok());
    assert!(
        builder
            .push_op(OpKind::LeaveHandler { region }, &[])
            .is_ok()
    );
    terminate(
        &mut builder,
        Terminator::Return {
            values: vec![tag; 4],
        },
    );
    let params = (0..4).map(|_| builder.fresh_value()).collect::<Vec<_>>();
    let handler = builder.create_block(params.iter().map(|&param| (Ty::Word, param)).collect());
    terminate(
        &mut builder,
        Terminator::Return {
            values: params.clone(),
        },
    );
    builder.add_handler_region(HandlerRegion {
        id: region,
        kind: HandlerKind::Catch,
        protected: vec![BlockId(0)],
        handler,
        cleanup: None,
        catch_tag: Some(tag),
        binding_targets: sources.iter().rev().copied().collect(),
        depth: 0,
        parent: None,
    });
    RebindingCatch {
        function: builder.finish(),
        sources,
        params,
    }
}

#[test]
fn a_catch_writes_no_param_over_a_value_it_still_has_to_copy() {
    let RebindingCatch {
        function,
        sources,
        params,
    } = rebinding_catch();
    for target in [AllocationTarget::X86_64, AllocationTarget::AArch64] {
        let allocation = allocate(&function, target);
        for &param in &params {
            for &source in &sources {
                assert_ne!(allocation.location(param), allocation.location(source));
            }
            for &other in params.iter().filter(|&&other| other != param) {
                assert_ne!(allocation.location(param), allocation.location(other));
            }
        }
        assert_eq!(verify_live_values(&function, &allocation), Ok(()));
    }
}

#[test]
fn the_independent_check_rejects_a_handler_param_that_starts_at_its_handler() {
    let RebindingCatch {
        function, params, ..
    } = rebinding_catch();
    let mut allocation = allocate(&function, AllocationTarget::AArch64);
    for interval in &mut allocation.intervals {
        if params.contains(&interval.value) {
            assert_eq!(interval.start, 0);
            interval.start = interval.end;
        }
    }
    assert_eq!(
        verify_live_values(&function, &allocation),
        Err(MachineVerificationError::IntervalMismatch)
    );
}
