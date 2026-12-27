//! The control-stack check of a prologue.

use ncl_asm_aarch64::{Assembler, Cond, Inst, Label, MemOperand, Reg, RegOrSp, Shift};

use super::lowering::{emit, emit_safepoint_call};
use crate::machine_verify::SafepointSite;
use crate::{CodegenError, FLAG_CALL, FRAME_HEADER_WORDS, RuntimeAbi, SafepointMap};

/// The out-of-line branch that [`check`] leaves for [`signal`] to emit.
#[derive(Clone, Copy)]
pub(super) struct Exhausted {
    label: Label,
    signal_address: u64,
}

/// Branch out of line when `body_bytes` below the frame header would
/// pass the stack limit. Nothing below the header has been written yet, so no
/// frame size can reach a guard page first.
pub(super) fn check(
    assembler: &mut Assembler,
    abi: &dyn RuntimeAbi,
    body_bytes: u32,
) -> Result<Option<Exhausted>, CodegenError> {
    let Some(stack) = abi
        .stack_check()
        .map_err(|error| CodegenError::Abi(error.to_string()))?
    else {
        return Ok(None);
    };
    let offset = u16::try_from(stack.limit_offset).map_err(|_| CodegenError::FrameOverflow)?;
    let exhausted = assembler.new_label();
    let lowest = Reg(17);
    if let Ok(imm) = u16::try_from(body_bytes)
        && imm <= 4095
    {
        emit(
            assembler,
            Inst::SubImm {
                rd: RegOrSp::Reg(lowest),
                rn: RegOrSp::Reg(Reg(29)),
                imm,
                shift: false,
            },
        )?;
    } else {
        for instruction in ncl_asm_aarch64::mov_imm64(lowest, u64::from(body_bytes)) {
            emit(assembler, instruction)?;
        }
        emit(
            assembler,
            Inst::Sub {
                rd: RegOrSp::Reg(lowest),
                rn: RegOrSp::Reg(Reg(29)),
                rm: lowest,
                shift: Shift::Lsl(0),
            },
        )?;
    }
    for instruction in [
        Inst::Ldr {
            rt: Reg(16),
            mem: MemOperand::Unsigned {
                base: RegOrSp::Reg(Reg(21)),
                offset,
                scale: 8,
            },
        },
        Inst::Cmp {
            rn: lowest,
            rm: Reg(16),
            shift: Shift::Lsl(0),
        },
        Inst::BCond {
            cond: Cond::Cc,
            label: exhausted,
        },
    ] {
        emit(assembler, instruction)?;
    }
    Ok(Some(Exhausted {
        label: exhausted,
        signal_address: stack.signal_address,
    }))
}

/// Emit the out-of-line branch of [`check`]: signal, then return to the caller
/// as a propagating exit does. The frame is still only its header, and the
/// arguments are dead, so the call has no roots of its own.
pub(super) fn signal(
    assembler: &mut Assembler,
    exhausted: Option<Exhausted>,
    maps: &mut Vec<SafepointMap>,
    sites: &mut Vec<SafepointSite>,
) -> Result<(), CodegenError> {
    let Some(Exhausted {
        label,
        signal_address,
    }) = exhausted
    else {
        return Ok(());
    };
    assembler
        .bind(label)
        .map_err(|error| CodegenError::Encode(error.to_string()))?;
    emit(
        assembler,
        Inst::Mov {
            rd: RegOrSp::Reg(Reg(0)),
            rn: RegOrSp::Reg(Reg(21)),
        },
    )?;
    for instruction in ncl_asm_aarch64::mov_imm64(Reg(17), signal_address) {
        emit(assembler, instruction)?;
    }
    let site = emit_safepoint_call(assembler)?;
    let header = u16::try_from(FRAME_HEADER_WORDS).map_err(|_| CodegenError::FrameOverflow)?;
    maps.push(
        SafepointMap::new(site.end_offset, header, header, &[], &[], FLAG_CALL)
            .map_err(|error| CodegenError::Encode(error.to_string()))?,
    );
    sites.push(site);
    for instruction in ncl_asm_aarch64::mov_imm64(Reg(0), ncl_sys::Word::ZERO.bits())
        .into_iter()
        .chain(ncl_asm_aarch64::mov_imm64(Reg(1), 0))
        .chain([
            Inst::Ldp {
                rt: Reg(29),
                rt2: Reg(30),
                mem: MemOperand::PostIndex {
                    base: RegOrSp::Sp,
                    offset: 32,
                },
            },
            Inst::Ret { rn: Reg(30) },
        ])
    {
        emit(assembler, instruction)?;
    }
    Ok(())
}
