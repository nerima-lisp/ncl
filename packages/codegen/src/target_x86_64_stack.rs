//! The control-stack check of a prologue.

use ncl_asm_x86_64::{Assembler, BinOp, Cond, Imm, Inst, Label, Mem, Reg};

use super::lowering::{ARGUMENT_COUNT, ENTRY, FRAME_POINTER, emit, emit_call, load_immediate};
use crate::isa_x86_64::THREAD_CONTEXT;
use crate::machine_verify::SafepointSite;
use crate::{CodegenError, FLAG_CALL, FRAME_HEADER_WORDS, RuntimeAbi, SafepointMap};

/// The out-of-line branch that [`check`] leaves for [`signal`] to emit.
#[derive(Clone, Copy)]
pub(super) struct Exhausted {
    label: Label,
    signal_address: u64,
}

/// Branch out of line when `body_bytes` below the frame pointer would
/// pass the stack limit. Nothing below it has been written yet, so no frame
/// size can reach a guard page first.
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
    let exhausted = assembler.new_label();
    emit(assembler, Inst::MovRR(ENTRY, FRAME_POINTER))?;
    if body_bytes > 0 {
        emit(
            assembler,
            Inst::BinRI(BinOp::Sub, ENTRY, body_bytes.cast_signed()),
        )?;
    }
    emit(
        assembler,
        Inst::CmpRM(ENTRY, Mem::base(THREAD_CONTEXT, stack.limit_offset)),
    )?;
    emit(assembler, Inst::Jcc(Cond::B, exhausted))?;
    Ok(Some(Exhausted {
        label: exhausted,
        signal_address: stack.signal_address,
    }))
}

/// Emit the out-of-line branch of [`check`]: signal, then return to the caller
/// as a propagating exit does. The frame is still only its header, the
/// callee-saved registers are untouched, and the arguments are dead, so the
/// call has no roots of its own.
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
    assembler.bind(label);
    emit(assembler, Inst::MovRR(ARGUMENT_COUNT, THREAD_CONTEXT))?;
    emit(
        assembler,
        Inst::MovRI(ENTRY, Imm::I64(signal_address.cast_signed())),
    )?;
    let site = emit_call(assembler)?;
    let header = u16::try_from(FRAME_HEADER_WORDS).map_err(|_| CodegenError::FrameOverflow)?;
    maps.push(
        SafepointMap::new(site.end_offset, header, header, &[], &[], FLAG_CALL)
            .map_err(|error| CodegenError::Encode(error.to_string()))?,
    );
    sites.push(site);
    load_immediate(
        assembler,
        Reg::Rax,
        i64::from_ne_bytes(ncl_sys::Word::ZERO.bits().to_ne_bytes()),
    )?;
    load_immediate(assembler, Reg::Rdx, 0)?;
    emit(assembler, Inst::MovRR(Reg::Rsp, FRAME_POINTER))?;
    emit(assembler, Inst::Pop(FRAME_POINTER))?;
    emit(assembler, Inst::Ret)
}
