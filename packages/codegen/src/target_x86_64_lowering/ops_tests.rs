use super::*;
use crate::tests_x86_64_fixture::X86_64FixtureAbi;
use crate::{Allocation, Location};
use ncl_asm_x86_64::Reg;
use ncl_ir::Ty;
use std::collections::BTreeMap;

const RBX: Location = Location::Register(Reg::Rbx as u16);
const R12: Location = Location::Register(Reg::R12 as u16);

fn slots(locations: &[Location]) -> ValueSlots {
    let allocation = Allocation {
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
    };
    ValueSlots {
        roots: crate::machine_verify::RootIndex::new(&allocation),
        allocation,
        outgoing_base: 0,
        callee_saved_base: 0,
        incoming_args_base: None,
    }
}

fn encode(instructions: impl IntoIterator<Item = Inst>) -> Result<Vec<u8>, CodegenError> {
    let mut assembler = Assembler::new();
    for instruction in instructions {
        emit(&mut assembler, instruction)?;
    }
    Ok(assembler.bytes().to_vec())
}

fn lowered(
    kind: OpKind,
    result: Option<(ValueId, Ty)>,
    slots: &ValueSlots,
) -> Result<Vec<u8>, CodegenError> {
    let function = ncl_ir::FunctionBuilder::new(
        ncl_ir::FunctionId(121),
        "single-operation",
        Vec::new(),
        Vec::new(),
    )
    .finish();
    let op = Op {
        results: result.into_iter().collect(),
        kind,
        loc: None,
    };
    let mut assembler = Assembler::new();
    lower_op(
        &mut assembler,
        &op,
        &function,
        BlockId(0),
        slots,
        &X86_64FixtureAbi,
        &HashMap::new(),
    )?;
    Ok(assembler.bytes().to_vec())
}

fn moved(slots: &ValueSlots, args: &[u32], params: &[u32]) -> Result<Vec<u8>, CodegenError> {
    let args = args.iter().copied().map(ValueId).collect::<Vec<_>>();
    let params = params
        .iter()
        .map(|value| BlockParam {
            value: ValueId(*value),
            ty: Ty::Word,
        })
        .collect::<Vec<_>>();
    let mut assembler = Assembler::new();
    move_args(&mut assembler, slots, &args, &params)?;
    Ok(assembler.bytes().to_vec())
}

#[test]
fn compares_materialise_the_condition_of_their_operator() {
    let slots = slots(&[RBX, Location::Spill(1), R12]);
    for (op, condition) in [
        (Compare::Eq, Cond::E),
        (Compare::Ne, Cond::Ne),
        (Compare::Lt, Cond::L),
        (Compare::Le, Cond::Le),
        (Compare::Gt, Cond::G),
        (Compare::Ge, Cond::Ge),
    ] {
        let kind = OpKind::Compare {
            op,
            left: ValueId(0),
            right: ValueId(1),
        };
        assert_eq!(
            lowered(kind, Some((ValueId(2), Ty::Bool)), &slots),
            encode([
                Inst::MovRR(Reg::R10, Reg::Rbx),
                Inst::MovRM(Reg::R11, Mem::base(Reg::Rbp, -16)),
                Inst::CmpRR(Reg::R10, Reg::R11),
                Inst::Setcc(condition, Reg::R10),
                Inst::Movzx(Reg::R10, Reg::R10, 8),
                Inst::MovRR(Reg::R12, Reg::R10),
            ]),
            "{op:?}"
        );
    }
}

#[test]
fn copies_and_the_function_object_reach_their_result_location() {
    let slots = slots(&[RBX, Location::Spill(1)]);
    assert_eq!(
        lowered(
            OpKind::Move { value: ValueId(0) },
            Some((ValueId(1), Ty::Word)),
            &slots
        ),
        encode([
            Inst::MovRR(Reg::R10, Reg::Rbx),
            Inst::MovMR(Mem::base(Reg::Rbp, -16), Reg::R10),
        ])
    );
    assert_eq!(
        lowered(
            OpKind::LoadFunctionObject,
            Some((ValueId(1), Ty::Word)),
            &slots
        ),
        encode([
            Inst::MovRM(Reg::R10, Mem::base(Reg::Rbp, 16)),
            Inst::MovMR(Mem::base(Reg::Rbp, -16), Reg::R10),
        ])
    );
}

#[test]
fn multiple_values_return_their_first_value_as_the_result() -> Result<(), CodegenError> {
    let slots = slots(&[RBX, Location::Spill(1), R12]);
    let code = lowered(
        OpKind::SetMultipleValues {
            values: vec![ValueId(1), ValueId(0)],
        },
        Some((ValueId(2), Ty::Word)),
        &slots,
    )?;
    assert!(code.ends_with(&encode([
        Inst::MovRM(Reg::R10, Mem::base(Reg::Rbp, -16)),
        Inst::MovRR(Reg::R12, Reg::R10),
    ])?));
    Ok(())
}

#[test]
fn block_moves_copy_only_what_changes_place() {
    let slots = slots(&[
        RBX,
        Location::Spill(1),
        Location::Spill(1),
        R12,
        Location::Spill(2),
    ]);
    assert_eq!(
        moved(&slots, &[1, 0], &[2, 4]),
        encode([
            Inst::MovRR(Reg::R11, Reg::Rbx),
            Inst::MovMR(Mem::base(Reg::Rbp, -24), Reg::R11),
        ])
    );
}

#[test]
fn overlapping_block_moves_stage_every_source_before_the_first_store() {
    let slots = slots(&[RBX, Location::Spill(1), R12]);
    assert_eq!(
        moved(&slots, &[0, 1], &[1, 0]),
        encode([
            Inst::MovRR(Reg::R11, Reg::Rbx),
            Inst::Push(Reg::R11),
            Inst::MovRM(Reg::R11, Mem::base(Reg::Rbp, -16)),
            Inst::Push(Reg::R11),
            Inst::Pop(Reg::R11),
            Inst::MovRR(Reg::Rbx, Reg::R11),
            Inst::Pop(Reg::R11),
            Inst::MovMR(Mem::base(Reg::Rbp, -16), Reg::R11),
        ])
    );
}

#[test]
fn malformed_block_moves_return_their_specific_errors() {
    let slots = slots(&[RBX]);
    assert!(matches!(
        moved(&slots, &[0], &[]),
        Err(CodegenError::Unsupported(message)) if message == "block argument arity mismatch"
    ));
    assert_eq!(
        moved(&slots, &[7], &[0]),
        Err(CodegenError::UnknownValue(ValueId(7)))
    );
    assert_eq!(
        moved(&slots, &[0], &[8]),
        Err(CodegenError::UnknownValue(ValueId(8)))
    );
}
