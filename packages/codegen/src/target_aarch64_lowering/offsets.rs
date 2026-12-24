use super::emit;
use crate::{Allocation, CodegenError, Location};
use ncl_asm_aarch64::{Assembler, Inst, Reg, RegOrSp, Shift};
use ncl_ir::ValueId;

fn spill_slot_offset(allocation: &Allocation, value: ValueId) -> Result<u32, CodegenError> {
    let Location::Spill(index) = allocation
        .location(value)
        .ok_or(CodegenError::UnknownValue(value))?
    else {
        // check-added-lines: allow(unsupported) register locations have no frame offset.
        return Err(CodegenError::Unsupported(
            "register value has no spill slot".into(),
        ));
    };
    index
        .checked_add(1)
        .and_then(|slot| slot.checked_mul(8))
        .ok_or(CodegenError::FrameOverflow)
}

/// Puts the address of the spill slot of `value` in `address`, which is the
/// only register this writes.
pub fn load_spill_address(
    assembler: &mut Assembler,
    allocation: &Allocation,
    value: ValueId,
    address: Reg,
) -> Result<(), CodegenError> {
    let offset = spill_slot_offset(allocation, value)?;
    if offset <= 4095 {
        return emit(
            assembler,
            Inst::SubImm {
                rd: RegOrSp::Reg(address),
                rn: RegOrSp::Reg(Reg(29)),
                imm: u16::try_from(offset).map_err(|_| CodegenError::FrameOverflow)?,
                shift: false,
            },
        );
    }
    for instruction in ncl_asm_aarch64::mov_imm64(address, u64::from(offset)) {
        emit(assembler, instruction)?;
    }
    emit(
        assembler,
        Inst::Sub {
            rd: RegOrSp::Reg(address),
            rn: RegOrSp::Reg(Reg(29)),
            rm: address,
            shift: Shift::Lsl(0),
        },
    )
}

pub fn spill_offset(index: usize) -> Result<i16, CodegenError> {
    let bytes = index.checked_mul(8).ok_or(CodegenError::FrameOverflow)?;
    i16::try_from(bytes)
        .map_err(|_| CodegenError::FrameOverflow)?
        .checked_neg()
        .ok_or(CodegenError::FrameOverflow)
}
