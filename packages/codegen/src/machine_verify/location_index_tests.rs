use super::*;
use std::collections::BTreeMap;

#[test]
fn index_matches_linear_lookup_for_duplicate_and_missing_values() {
    let allocation = Allocation {
        intervals: Vec::new(),
        locations: vec![
            (ValueId(1), Location::Spill(2)),
            (ValueId(1), Location::Register(3)),
            (ValueId(2), Location::Register(4)),
        ],
        spill_words: 3,
        safepoint_registers: BTreeMap::new(),
        safepoint_values: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let index = location_index(&allocation);
    for value in [ValueId(1), ValueId(2), ValueId(3)] {
        assert_eq!(index.get(&value).copied(), allocation.location(value));
    }
}

fn interval(value: u32, ty: Ty) -> crate::LiveInterval {
    crate::LiveInterval {
        value: ValueId(value),
        start: 0,
        end: 1,
        ty,
        crosses_call: false,
        crosses_safepoint: false,
        crosses_handler: false,
    }
}

fn allocation_of(
    intervals: Vec<crate::LiveInterval>,
    locations: Vec<(u32, Location)>,
) -> Allocation {
    Allocation {
        intervals,
        locations: locations
            .into_iter()
            .map(|(value, location)| (ValueId(value), location))
            .collect(),
        spill_words: 2,
        safepoint_registers: BTreeMap::new(),
        safepoint_values: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    }
}

#[test]
fn roots_are_the_live_word_values_at_their_locations() {
    let mut allocation = allocation_of(
        vec![
            interval(1, Ty::Word),
            interval(2, Ty::Word),
            interval(3, Ty::Word),
            interval(4, Ty::I64),
            interval(5, Ty::Word),
        ],
        vec![
            (1, Location::Register(6)),
            (2, Location::Spill(1)),
            (4, Location::Spill(0)),
            (5, Location::Spill(u32::MAX)),
        ],
    );
    allocation
        .safepoint_values
        .insert(0, (1..=5).map(ValueId).collect());
    assert_eq!(
        root_locations_at(&allocation, 0, 0),
        (vec![6], vec![crate::FRAME_HEADER_WORDS + 1])
    );
    assert_eq!(
        root_locations_at(&allocation, 1, 0),
        (Vec::new(), Vec::new())
    );
}

#[test]
fn locations_that_cannot_hold_their_values_are_rejected() {
    let one = || vec![interval(1, Ty::Word)];
    let two = || vec![interval(1, Ty::Word), interval(2, Ty::Word)];
    let target = AllocationTarget::AArch64;
    assert!(valid_locations(
        &allocation_of(one(), vec![(1, Location::Register(6))]),
        target
    ));
    for rejected in [
        allocation_of(one(), Vec::new()),
        allocation_of(one(), vec![(2, Location::Register(6))]),
        allocation_of(one(), vec![(1, Location::Register(0))]),
        allocation_of(one(), vec![(1, Location::Spill(2))]),
        allocation_of(
            two(),
            vec![(1, Location::Register(6)), (1, Location::Register(7))],
        ),
        allocation_of(
            two(),
            vec![(1, Location::Register(6)), (2, Location::Register(6))],
        ),
    ] {
        assert!(!valid_locations(&rejected, target), "{rejected:?}");
    }
}
