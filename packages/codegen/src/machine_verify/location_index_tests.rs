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
