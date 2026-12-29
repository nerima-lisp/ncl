use super::super::{AllocationTarget, allocate};
use super::*;
use crate::machine_verify::root_locations_at;
use ncl_ir::{Constant, Function, FunctionBuilder, FunctionId, OpKind, Param, Terminator, Ty};

const TARGETS: [AllocationTarget; 2] = [AllocationTarget::X86_64, AllocationTarget::AArch64];

/// Calls that each keep a different part of twelve constants alive.
fn calls_over_live_values() -> Result<Function, String> {
    let callee = Param {
        name: "callee".into(),
        ty: Ty::Word,
    };
    let mut builder = FunctionBuilder::new(FunctionId(0), "calls", vec![callee], vec![Ty::Word]);
    let constant = builder.add_constant(Constant::Fixnum(1));
    let mut values = Vec::new();
    for _ in 0..12 {
        values.extend(builder.push_op(OpKind::Const { result: constant }, &[Ty::Word])?);
    }
    while values.len() > 1 {
        let args = values.split_off(values.len().saturating_sub(3).max(1));
        let call = OpKind::Call {
            function: ValueId(0),
            args,
        };
        builder.push_op(call, &[Ty::Word])?;
    }
    builder.terminate(Terminator::Return { values })?;
    Ok(builder.finish())
}

fn first_entry(allocation: &Allocation, value: ValueId) -> Option<Location> {
    allocation
        .locations
        .iter()
        .find(|(id, _)| *id == value)
        .map(|(_, location)| *location)
}

#[test]
fn the_index_agrees_with_the_first_entry_even_after_edits() -> Result<(), String> {
    let edits: [fn(&mut Allocation); 9] = [
        |_| {},
        |allocation| allocation.location_index = LocationIndex::default(),
        |allocation| allocation.locations.clear(),
        |allocation| allocation.locations.reverse(),
        |allocation| allocation.locations[0].1 = Location::Register(31),
        |allocation| {
            allocation.locations.pop();
        },
        |allocation| {
            allocation.locations.remove(0);
        },
        |allocation| {
            let (first, _) = allocation.locations[0];
            allocation.locations.push((first, Location::Register(31)));
        },
        |allocation| {
            let (last, _) = allocation.locations[allocation.locations.len() - 1];
            allocation
                .locations
                .insert(0, (last, Location::Register(31)));
        },
    ];
    for target in TARGETS {
        let allocation = allocate(&calls_over_live_values()?, target);
        assert_eq!(
            allocation.location_index.0.len(),
            allocation.locations.len()
        );
        for (edit, apply) in edits.iter().enumerate() {
            let mut edited = allocation.clone();
            apply(&mut edited);
            for value in (0..32).map(ValueId) {
                assert_eq!(
                    edited.location(value),
                    first_entry(&edited, value),
                    "{target:?} edit {edit} {value:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn safepoint_roots_do_not_depend_on_the_index() -> Result<(), String> {
    for target in TARGETS {
        let indexed = allocate(&calls_over_live_values()?, target);
        let scanned = Allocation {
            location_index: LocationIndex::default(),
            ..indexed.clone()
        };
        let mut slots_seen = 0;
        let indexed_roots = crate::machine_verify::RootIndex::new(&indexed);
        let scanned_roots = crate::machine_verify::RootIndex::new(&scanned);
        for (position, registers) in &indexed.safepoint_registers {
            let roots = root_locations_at(&indexed, &indexed_roots, *position);
            assert_eq!(
                roots,
                root_locations_at(&scanned, &scanned_roots, *position)
            );
            assert_eq!(&roots.0, registers);
            slots_seen += roots.1.len();
        }
        assert!(slots_seen > 0, "{target:?}");
    }
    Ok(())
}

#[test]
fn root_index_preserves_a_valid_hint_for_a_duplicate_location() {
    let value = ValueId(1);
    let allocation = Allocation {
        intervals: vec![crate::LiveInterval {
            value,
            start: 0,
            end: 1,
            ty: Ty::Word,
            crosses_call: false,
            crosses_safepoint: true,
            crosses_handler: false,
        }],
        locations: vec![(value, Location::Spill(0)), (value, Location::Register(31))],
        location_index: LocationIndex(HashMap::from([(value, 1)])),
        spill_words: 1,
        safepoint_registers: std::collections::BTreeMap::new(),
        safepoint_values: std::collections::BTreeMap::from([(0, vec![value])]),
        outgoing_base: 0,
        incoming_args_base: None,
    };
    assert_eq!(allocation.location(value), Some(Location::Register(31)));
    let roots = crate::machine_verify::RootIndex::new(&allocation);
    assert_eq!(
        root_locations_at(&allocation, &roots, 0),
        (vec![31], Vec::new())
    );
}
