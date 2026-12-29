use crate::FLAG_CALL;
use crate::{Allocation, CodegenError, FrameLayout, SafepointMap};
use ncl_asm_aarch64::{Assembler, Inst, MemOperand, Reg, RegOrSp};
use ncl_ir::Function;

pub(super) fn add_map(
    maps: &mut Vec<SafepointMap>,
    pc: u32,
    frame: FrameLayout,
    allocation: &Allocation,
    root_index: &crate::machine_verify::RootIndex,
    position: u32,
    flags: u32,
) -> Result<(), CodegenError> {
    let slots = u16::try_from(frame.frame_words).map_err(|_| CodegenError::FrameOverflow)?;
    let (registers, roots) =
        crate::machine_verify::root_locations_at(allocation, root_index, position);
    let mut live_slots = roots
        .into_iter()
        .map(|slot| u16::try_from(slot).map_err(|_| CodegenError::FrameOverflow))
        .collect::<Result<Vec<_>, _>>()?;
    if flags & FLAG_CALL != 0 {
        let base = 4u32
            .checked_add(allocation.outgoing_base)
            .ok_or(CodegenError::FrameOverflow)?;
        for offset in 0..frame.outgoing_words {
            live_slots.push(
                u16::try_from(
                    base.checked_add(offset)
                        .ok_or(CodegenError::FrameOverflow)?,
                )
                .map_err(|_| CodegenError::FrameOverflow)?,
            );
        }
    }
    if let Some(base) = allocation.incoming_args_base {
        for offset in 0..5 {
            live_slots.push(
                4u16.checked_add(
                    u16::try_from(
                        base.checked_add(offset)
                            .ok_or(CodegenError::FrameOverflow)?,
                    )
                    .map_err(|_| CodegenError::FrameOverflow)?,
                )
                .ok_or(CodegenError::FrameOverflow)?,
            );
        }
    }
    live_slots.sort_unstable();
    live_slots.dedup();
    let map = SafepointMap::new(pc, slots, slots, &live_slots, &registers, flags)
        .map_err(|error| CodegenError::Encode(error.to_string()))?;
    crate::machine_verify::verify_safepoint_map(
        allocation, root_index, frame, position, flags, &map,
    )?;
    maps.push(map);
    Ok(())
}

fn emit(assembler: &mut Assembler, instruction: &Inst) -> Result<(), CodegenError> {
    assembler
        .emit(instruction)
        .map_err(|error| CodegenError::Encode(error.to_string()))
}

/// Loads the `position`th argument into `x16`, or `NIL` when the tagged argument
/// count in `x0` does not reach it.
fn load_argument_or_nil(
    assembler: &mut Assembler,
    position: usize,
    source: &Inst,
) -> Result<(), CodegenError> {
    let position = i64::try_from(position).map_err(|_| CodegenError::FrameOverflow)?;
    for instruction in ncl_asm_aarch64::mov_imm64(Reg(16), ncl_sys::Word::NIL.bits()) {
        emit(assembler, &instruction)?;
    }
    for instruction in ncl_asm_aarch64::mov_imm64(Reg(17), ncl_sys::Word::fixnum(position).bits()) {
        emit(assembler, &instruction)?;
    }
    emit(
        assembler,
        &Inst::Cmp {
            rn: Reg(0),
            rm: Reg(17),
            shift: ncl_asm_aarch64::Shift::Lsl(0),
        },
    )?;
    let absent = assembler.new_label();
    emit(
        assembler,
        &Inst::BCond {
            cond: ncl_asm_aarch64::Cond::Cc,
            label: absent,
        },
    )?;
    emit(assembler, source)?;
    assembler
        .bind(absent)
        .map_err(|error| CodegenError::Encode(error.to_string()))
}

pub(super) fn initialize_arguments(
    assembler: &mut Assembler,
    function: &Function,
    allocation: &Allocation,
) -> Result<(), CodegenError> {
    let generated_lambda = function
        .params
        .first()
        .is_some_and(|parameter| parameter.name == "argc");
    for (index, _parameter) in function.params.iter().enumerate() {
        let value = ncl_ir::ValueId(u32::try_from(index).map_err(|_| CodegenError::FrameOverflow)?);
        let register_index = if generated_lambda {
            index
        } else {
            index.saturating_add(1)
        };
        let register = (register_index < 5)
            .then(|| u8::try_from(register_index).map(Reg))
            .transpose()
            .map_err(|_| CodegenError::FrameOverflow)?;
        let optional_position = (generated_lambda && index > 0).then_some(index);
        if let (Some(register), None) = (register, optional_position) {
            super::lowering::store_value(assembler, allocation, value, register)?;
            continue;
        }
        let source = if let Some(register) = register {
            Inst::Mov {
                rd: RegOrSp::Reg(Reg(16)),
                rn: RegOrSp::Reg(register),
            }
        } else {
            let rest_offset = (register_index - 5)
                .checked_mul(8)
                .and_then(|offset| u16::try_from(offset).ok())
                .ok_or(CodegenError::FrameOverflow)?;
            Inst::Ldr {
                rt: Reg(16),
                mem: MemOperand::Unsigned {
                    base: RegOrSp::Reg(Reg(5)),
                    offset: rest_offset,
                    scale: 8,
                },
            }
        };
        if let Some(position) = optional_position {
            load_argument_or_nil(assembler, position, &source)?;
        } else {
            emit(assembler, &source)?;
        }
        super::lowering::store_value(assembler, allocation, value, Reg(16))?;
    }
    Ok(())
}
