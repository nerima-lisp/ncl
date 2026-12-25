use super::*;
use crate::Location;
use ncl_ir::Ty;
use std::collections::BTreeMap;

fn allocation(locations: &[Location]) -> Allocation {
    Allocation {
        intervals: Vec::new(),
        locations: (0_u32..)
            .map(ValueId)
            .zip(locations.iter().copied())
            .collect(),
        location_index: crate::LocationIndex::default(),
        spill_words: 0,
        safepoint_registers: BTreeMap::new(),
        safepoint_values: BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    }
}

fn moved(allocation: &Allocation, args: &[u32], params: &[u32]) -> Result<Vec<u8>, CodegenError> {
    let args = args.iter().copied().map(ValueId).collect::<Vec<_>>();
    let params = params
        .iter()
        .map(|value| BlockParam {
            value: ValueId(*value),
            ty: Ty::Word,
        })
        .collect::<Vec<_>>();
    let mut assembler = Assembler::new();
    move_args(&mut assembler, allocation, &args, &params)?;
    finished(assembler)
}

fn finished(assembler: Assembler) -> Result<Vec<u8>, CodegenError> {
    let blob = assembler
        .finish()
        .map_err(|error| CodegenError::Encode(error.to_string()))?;
    Ok(blob.bytes)
}

#[test]
fn malformed_moves_return_their_specific_errors() {
    let allocation = allocation(&[Location::Register(19)]);
    assert!(matches!(
        moved(&allocation, &[0], &[]),
        Err(CodegenError::Unsupported(message)) if message == "block argument arity mismatch"
    ));
    assert_eq!(
        moved(&allocation, &[7], &[0]),
        Err(CodegenError::UnknownValue(ValueId(7)))
    );
    assert_eq!(
        moved(&allocation, &[0], &[8]),
        Err(CodegenError::UnknownValue(ValueId(8)))
    );
}

#[test]
fn moves_between_equal_locations_emit_nothing() {
    let same = allocation(&[
        Location::Register(19),
        Location::Register(19),
        Location::Spill(2),
        Location::Spill(2),
    ]);
    assert_eq!(moved(&same, &[0, 2], &[1, 3]), Ok(Vec::new()));
}

#[test]
fn overlapping_moves_report_a_staging_area_that_does_not_fit() {
    let swapped = allocation(&[Location::Register(19), Location::Register(20)]);
    let swap = |count: usize| {
        let args = [0, 1].repeat(count / 2);
        let params = [1, 0].repeat(count / 2);
        moved(&swapped, &args, &params)
    };
    assert!(swap(510).is_ok());
    assert!(matches!(swap(512), Err(CodegenError::Encode(_))));
    assert_eq!(swap(8192), Err(CodegenError::FrameOverflow));
}

#[test]
fn overlapping_moves_stage_each_argument_in_its_own_word() -> Result<(), CodegenError> {
    let swapped = allocation(&[Location::Register(19), Location::Register(20)]);
    let stack = |offset| MemOperand::Unsigned {
        base: RegOrSp::Sp,
        offset,
        scale: 8,
    };
    let copy = |to, from| Inst::Mov {
        rd: RegOrSp::Reg(Reg(to)),
        rn: RegOrSp::Reg(Reg(from)),
    };
    let store = |offset| Inst::Str {
        rt: Reg(16),
        mem: stack(offset),
    };
    let load = |offset| Inst::Ldr {
        rt: Reg(16),
        mem: stack(offset),
    };
    let mut expected = Assembler::new();
    for instruction in [
        Inst::SubImm {
            rd: RegOrSp::Sp,
            rn: RegOrSp::Sp,
            imm: 16,
            shift: false,
        },
        copy(16, 19),
        store(0),
        copy(16, 20),
        store(8),
        load(0),
        copy(20, 16),
        load(8),
        copy(19, 16),
        Inst::AddImm {
            rd: RegOrSp::Sp,
            rn: RegOrSp::Sp,
            imm: 16,
            shift: false,
        },
    ] {
        emit(&mut expected, instruction)?;
    }
    assert_eq!(moved(&swapped, &[0, 1], &[1, 0])?, finished(expected)?);
    Ok(())
}
