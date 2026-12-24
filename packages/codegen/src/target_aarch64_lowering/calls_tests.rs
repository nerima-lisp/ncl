use super::*;
use crate::Location;
use std::collections::BTreeMap;

fn lower_with_argument_count(count: usize) -> Result<(), CodegenError> {
    let allocation = Allocation {
        intervals: Vec::new(),
        locations: vec![(ValueId(0), Location::Register(19))],
        location_index: crate::LocationIndex::default(),
        spill_words: 0,
        safepoint_registers: BTreeMap::new(),
        safepoint_values: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    };
    let args = vec![ValueId(0); count + 1];
    lower_call(&mut Assembler::new(), ValueId(0), &args, &allocation)
}

#[test]
fn outgoing_offsets_enforce_encoding_and_conversion_limits() {
    assert!(lower_with_argument_count(4099).is_ok());
    assert!(matches!(
        lower_with_argument_count(4100),
        Err(CodegenError::Encode(_))
    ));
    assert!(matches!(
        lower_with_argument_count(8196),
        Err(CodegenError::FrameOverflow)
    ));
}
