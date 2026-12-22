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
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let index = location_index(&allocation);
    for value in [ValueId(1), ValueId(2), ValueId(3)] {
        assert_eq!(index.get(&value).copied(), allocation.location(value));
    }
}

#[test]
fn root_index_starts_parameters_at_and_other_values_after_their_interval_start() {
    let function = ncl_ir::FunctionBuilder::new(
        ncl_ir::FunctionId(1),
        "root-ranges",
        vec![ncl_ir::Param {
            name: "parameter".into(),
            ty: Ty::Word,
        }],
        Vec::new(),
    )
    .finish();
    let interval = |value, start, end| crate::LiveInterval {
        value: ValueId(value),
        ty: Ty::Word,
        start,
        end,
        crosses_call: true,
        crosses_safepoint: true,
        crosses_handler: false,
    };
    let allocation = Allocation {
        intervals: vec![interval(7, 2, 4), interval(0, 0, 2)],
        locations: vec![
            (ValueId(7), Location::Spill(1)),
            (ValueId(0), Location::Spill(0)),
        ],
        spill_words: 2,
        safepoint_registers: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let index = RootIndex::new(&function, &allocation);
    let header = crate::FRAME_HEADER_WORDS;
    assert_eq!(index.at(0, 0).1, vec![header]);
    assert_eq!(index.at(2, 0).1, vec![header]);
    assert_eq!(index.at(3, 0).1, vec![header + 1]);
    assert_eq!(index.at(4, 0).1, vec![header + 1]);
    assert!(index.at(5, 0).1.is_empty());
}

#[test]
fn root_index_omits_values_that_can_never_be_located_roots() {
    let function =
        ncl_ir::FunctionBuilder::new(ncl_ir::FunctionId(1), "unrooted", Vec::new(), Vec::new())
            .finish();
    let interval = |value, start| crate::LiveInterval {
        value: ValueId(value),
        ty: Ty::Word,
        start,
        end: u32::MAX,
        crosses_call: true,
        crosses_safepoint: true,
        crosses_handler: false,
    };
    let allocation = Allocation {
        intervals: vec![interval(1, 0), interval(2, u32::MAX)],
        locations: vec![(ValueId(2), Location::Spill(0))],
        spill_words: 1,
        safepoint_registers: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let index = RootIndex::new(&function, &allocation);
    assert_eq!(index.at(1, 0), (Vec::new(), Vec::new()));
    assert_eq!(index.at(u32::MAX, 0), (Vec::new(), Vec::new()));
}
