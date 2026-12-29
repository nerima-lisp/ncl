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
        location_index: crate::LocationIndex::default(),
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
        location_index: crate::LocationIndex::default(),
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
    let index = RootIndex::new(&allocation);
    assert_eq!(
        root_locations_at(&allocation, &index, 0),
        (vec![6], vec![crate::FRAME_HEADER_WORDS + 1])
    );
    assert_eq!(
        root_locations_at(&allocation, &index, 1),
        (Vec::new(), Vec::new())
    );
}

#[test]
fn roots_include_a_value_when_any_interval_is_a_word() {
    let mut allocation = allocation_of(
        vec![
            interval(1, Ty::I64),
            interval(1, Ty::Word),
            interval(2, Ty::Word),
            interval(2, Ty::I64),
            interval(3, Ty::I64),
            interval(4, Ty::Word),
            interval(5, Ty::Word),
        ],
        vec![
            (1, Location::Register(7)),
            (2, Location::Spill(1)),
            (3, Location::Register(8)),
            (5, Location::Spill(u32::MAX)),
        ],
    );
    allocation.safepoint_values.insert(
        0,
        vec![
            ValueId(5),
            ValueId(4),
            ValueId(3),
            ValueId(2),
            ValueId(1),
            ValueId(1),
        ],
    );
    let index = RootIndex::new(&allocation);
    assert_eq!(
        root_locations_at(&allocation, &index, 0),
        (vec![7], vec![crate::FRAME_HEADER_WORDS + 1])
    );
}

/// The lookup as it was before it stopped hashing every interval.
fn roots_by_word_set(allocation: &Allocation, position: u32) -> (Vec<u16>, Vec<u32>) {
    let words = allocation
        .intervals
        .iter()
        .filter(|interval| interval.ty == Ty::Word)
        .map(|interval| interval.value)
        .collect::<HashSet<_>>();
    let (mut registers, mut slots) = (Vec::new(), Vec::new());
    for value in allocation
        .safepoint_values
        .get(&position)
        .into_iter()
        .flatten()
        .filter(|value| words.contains(value))
    {
        match allocation.location(*value) {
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

#[test]
fn roots_match_the_word_set_lookup_for_every_mix_of_values() {
    // Interval order is not value order, values 2 and 6 are listed twice with
    // two types, and 9 and 10 have no interval or no location.
    let allocation = allocation_of(
        [(7, Ty::Word), (2, Ty::I64), (4, Ty::I64), (1, Ty::Word)]
            .into_iter()
            .chain([(2, Ty::Word), (6, Ty::Word), (6, Ty::Word), (3, Ty::Word)])
            .chain([(8, Ty::Word), (10, Ty::Word)])
            .map(|(value, ty)| interval(value, ty))
            .collect(),
        vec![
            (1, Location::Register(9)),
            (2, Location::Register(7)),
            (3, Location::Spill(1)),
            (4, Location::Spill(0)),
            (6, Location::Spill(1)),
            (7, Location::Register(9)),
            (8, Location::Spill(u32::MAX)),
            (9, Location::Register(6)),
        ],
    );
    let index = RootIndex::new(&allocation);
    // Every subset of the values, listed descending with each one repeated.
    for mask in 0u32..1 << 11 {
        let mut allocation = allocation.clone();
        let live = (0..11)
            .rev()
            .filter(|bit| mask & (1 << bit) != 0)
            .flat_map(|value| [ValueId(value), ValueId(value)])
            .collect();
        allocation.safepoint_values.insert(0, live);
        assert_eq!(
            root_locations_at(&allocation, &index, 0),
            roots_by_word_set(&allocation, 0),
            "mask {mask:#b}"
        );
    }
}

#[test]
fn a_shared_location_is_rejected_exactly_when_its_intervals_overlap() {
    let spans = (0..4)
        .flat_map(|start| (start..4).map(move |end| (start, end)))
        .collect::<Vec<_>>();
    let places = [
        Location::Register(6),
        Location::Register(7),
        Location::Spill(0),
    ];
    let choices = spans
        .iter()
        .flat_map(|&span| places.map(|place| (span, place)))
        .collect::<Vec<_>>();
    for first in &choices {
        for second in &choices {
            for third in &choices {
                let chosen = [first, second, third];
                let allocation = allocation_of(
                    (0u32..)
                        .zip(chosen)
                        .map(|(value, &((start, end), _))| crate::LiveInterval {
                            start,
                            end,
                            ..interval(value, Ty::Word)
                        })
                        .collect(),
                    (0u32..)
                        .zip(chosen)
                        .map(|(value, &(_, place))| (value, place))
                        .collect(),
                );
                let disjoint = chosen.iter().enumerate().all(|(index, left)| {
                    let &((start, end), place) = *left;
                    chosen.iter().skip(index + 1).all(
                        |&&((other_start, other_end), other_place)| {
                            place != other_place || end < other_start || other_end < start
                        },
                    )
                });
                assert_eq!(
                    valid_locations(&allocation, AllocationTarget::AArch64),
                    disjoint,
                    "{chosen:?}"
                );
            }
        }
    }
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

#[test]
fn a_spill_slot_that_holds_words_and_raw_values_is_rejected() {
    let shared = |types: [Ty; 2], place| {
        let intervals = (0u32..).zip(types).map(|(value, ty)| {
            let start = value * 2;
            crate::LiveInterval {
                start,
                end: start + 1,
                ..interval(value, ty)
            }
        });
        valid_locations(
            &allocation_of(intervals.collect(), vec![(0, place), (1, place)]),
            AllocationTarget::AArch64,
        )
    };
    let (register, slot) = (Location::Register(6), Location::Spill(0));
    assert!(shared([Ty::Word, Ty::Word], slot));
    assert!(shared([Ty::F64, Ty::I64], slot));
    assert!(!shared([Ty::Word, Ty::I64], slot));
    assert!(!shared([Ty::Address, Ty::Word], slot));
    assert!(shared([Ty::Word, Ty::I64], register));
}
