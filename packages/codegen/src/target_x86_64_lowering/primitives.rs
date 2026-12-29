use super::ops::{lower_write_barrier, materialise_boolean, untag_function_object};
use super::{
    ARGUMENT_COUNT, ARGUMENT_REGISTERS, ENTRY, FUNCTION_OBJECT, RETURN_VALUE, ValueSlots, emit,
    emit_call, load_heap_constant, load_immediate, load_slot, lower_runtime_builtin, store_slot,
};
use crate::isa_x86_64::THREAD_CONTEXT;
use crate::machine_verify::SafepointSite;
use crate::{CodegenError, ConstantName, RuntimeAbi, RuntimeFunction};
use ncl_asm_x86_64::{Assembler, BinOp, Cond, Inst, Mem, Scale, Shift};
use ncl_ir::{DebugLocationId, Prim, ValueId};

const SIMPLE_VECTOR_DATA_OFFSET: i32 = 16;
const SIMPLE_VECTOR_DATA_SLOT: i32 = 1;
const FIXNUM_SHIFT: u8 = 1;
// check-added-lines: allow(panic) compile-time layout invariant, not a runtime panic.
const _: () = assert!(
    (ncl_object::simple_vector_offset::DATA + 1) * std::mem::size_of::<ncl_sys::Word>() == 16
);
// check-added-lines: allow(panic) compile-time layout invariant, not a runtime panic.
const _: () = assert!(ncl_object::simple_vector_offset::DATA == 1);
// check-added-lines: allow(panic) compile-time tag invariant, not a runtime panic.
const _: () = assert!(ncl_sys::FIXNUM_TAG_BITS == 1);

fn emit_sequence(
    assembler: &mut Assembler,
    instructions: impl IntoIterator<Item = Inst>,
) -> Result<(), CodegenError> {
    instructions
        .into_iter()
        .try_for_each(|instruction| emit(assembler, instruction))
}

fn lower_indexed_write_barrier(
    assembler: &mut Assembler,
    owner: ValueId,
    index: ValueId,
    slots: &ValueSlots,
    abi: &dyn RuntimeAbi,
) -> Result<(), CodegenError> {
    let argument_register = super::ARGUMENT_REGISTERS
        .first()
        .copied()
        .ok_or(CodegenError::FrameOverflow)?;
    load_slot(assembler, slots, index, RETURN_VALUE)
        .and_then(|()| {
            emit_sequence(
                assembler,
                [
                    Inst::ShiftImm(Shift::Sar, RETURN_VALUE, FIXNUM_SHIFT),
                    Inst::BinRI(BinOp::Add, RETURN_VALUE, SIMPLE_VECTOR_DATA_SLOT),
                ],
            )
        })
        .and_then(|()| {
            lower_runtime_builtin(
                assembler,
                RuntimeFunction::WriteBarrier,
                &[0],
                &[owner],
                slots,
                abi,
            )
        })
        .and_then(|()| emit(assembler, Inst::MovRR(argument_register, RETURN_VALUE)))
        .and_then(|()| emit_call(assembler).map(|_| ()))
}

fn lower_simple_vector_reference(
    assembler: &mut Assembler,
    args: &[ValueId],
    result: Option<ValueId>,
    slots: &ValueSlots,
) -> Result<(), CodegenError> {
    if args.get(1).is_none() {
        // check-added-lines: allow(unsupported) report malformed simple-vector operands.
        return Err(CodegenError::Unsupported(
            "simple-vector reference has no index operand".into(),
        ));
    }
    emit_sequence(
        assembler,
        [
            Inst::BinRI(BinOp::And, FUNCTION_OBJECT, -8),
            Inst::MovRM(
                FUNCTION_OBJECT,
                Mem::indexed(
                    FUNCTION_OBJECT,
                    ENTRY,
                    Scale::Four,
                    SIMPLE_VECTOR_DATA_OFFSET,
                ),
            ),
        ],
    )
    .and_then(|()| {
        result.map_or(Ok(()), |result| {
            store_slot(assembler, slots, result, FUNCTION_OBJECT)
        })
    })
}

fn lower_simple_vector_set(
    assembler: &mut Assembler,
    owner: ValueId,
    args: &[ValueId],
    result: Option<ValueId>,
    slots: &ValueSlots,
    abi: &dyn RuntimeAbi,
) -> Result<(), CodegenError> {
    let Some(index) = args.get(1).copied() else {
        // check-added-lines: allow(unsupported) report malformed aset operands.
        return Err(CodegenError::Unsupported(
            "aset has no index operand".into(),
        ));
    };
    let Some(value) = args.get(2).copied() else {
        // check-added-lines: allow(unsupported) report malformed aset operands.
        return Err(CodegenError::Unsupported(
            "aset has no value operand".into(),
        ));
    };
    load_slot(assembler, slots, value, RETURN_VALUE)
        .and_then(|()| {
            emit_sequence(
                assembler,
                [
                    Inst::BinRI(BinOp::And, FUNCTION_OBJECT, -8),
                    Inst::MovMR(
                        Mem::indexed(
                            FUNCTION_OBJECT,
                            ENTRY,
                            Scale::Four,
                            SIMPLE_VECTOR_DATA_OFFSET,
                        ),
                        RETURN_VALUE,
                    ),
                ],
            )
        })
        .and_then(|()| lower_indexed_write_barrier(assembler, owner, index, slots, abi))
        .and_then(|()| {
            result.map_or(Ok(()), |result| {
                store_slot(assembler, slots, result, FUNCTION_OBJECT)
            })
        })
}

pub(super) fn lower_prim(
    assembler: &mut Assembler,
    prim: &Prim,
    args: &[ValueId],
    result: Option<ValueId>,
    slots: &ValueSlots,
    abi: &dyn RuntimeAbi,
) -> Result<(), CodegenError> {
    let Some(first) = args.first() else {
        // check-added-lines: allow(unsupported) existing codegen error variant
        return Err(CodegenError::Unsupported(
            "primitive has no operands".into(),
        ));
    };
    load_slot(assembler, slots, *first, FUNCTION_OBJECT)?;
    if let Some(second) = args.get(1) {
        load_slot(assembler, slots, *second, ENTRY)?;
    }
    match prim {
        Prim::FixnumAdd => emit(assembler, Inst::BinRR(BinOp::Add, FUNCTION_OBJECT, ENTRY)),
        Prim::FixnumSub => emit(assembler, Inst::BinRR(BinOp::Sub, FUNCTION_OBJECT, ENTRY)),
        Prim::FixnumMul => emit_sequence(
            assembler,
            [
                Inst::ShiftImm(Shift::Sar, ENTRY, FIXNUM_SHIFT),
                Inst::ImulRR(FUNCTION_OBJECT, ENTRY),
            ],
        ),
        Prim::FixnumEq | Prim::Eq | Prim::Eql | Prim::FixnumLt | Prim::FixnumLe => {
            let condition = if matches!(prim, Prim::FixnumLt) {
                Cond::L
            } else if matches!(prim, Prim::FixnumLe) {
                Cond::Le
            } else {
                Cond::E
            };
            emit(assembler, Inst::CmpRR(FUNCTION_OBJECT, ENTRY))
                .and_then(|()| materialise_boolean(assembler, condition))
        }
        Prim::Svref | Prim::Aref => {
            return lower_simple_vector_reference(assembler, args, result, slots);
        }
        Prim::Rplaca | Prim::Rplacd => {
            let offset = if matches!(prim, Prim::Rplacd) { 8 } else { 0 };
            untag_function_object(assembler)
                .and_then(|()| {
                    emit(
                        assembler,
                        Inst::MovMR(Mem::base(FUNCTION_OBJECT, offset), ENTRY),
                    )
                })
                .and_then(|()| {
                    lower_write_barrier(
                        assembler,
                        *first,
                        i64::from(u8::from(matches!(prim, Prim::Rplacd))),
                        slots,
                        abi,
                    )
                })
        }
        Prim::Aset => {
            return lower_simple_vector_set(assembler, *first, args, result, slots, abi);
        }
        Prim::Car
        | Prim::Cdr
        | Prim::FixnumDiv
        | Prim::Typep
        | Prim::CharacterPredicate(_)
        | Prim::StructureSlot(_) => {
            // check-added-lines: allow(unsupported) existing codegen error variant
            return Err(CodegenError::Unsupported(format!(
                "primitive is not available: {prim:?}"
            )));
        }
    }?;
    if let Some(result) = result {
        store_slot(assembler, slots, result, FUNCTION_OBJECT)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct CheckedCarCdr<'a> {
    pub(super) prim: &'a Prim,
    pub(super) args: &'a [ValueId],
    pub(super) result: Option<ValueId>,
    pub(super) source_origin: Option<DebugLocationId>,
}

pub(super) fn lower_checked_car_cdr(
    assembler: &mut Assembler,
    operation: CheckedCarCdr<'_>,
    slots: &ValueSlots,
    abi: &dyn RuntimeAbi,
    context: &super::dispatch::CallCheckContext<'_>,
) -> Result<SafepointSite, CodegenError> {
    let [datum] = operation.args else {
        // check-added-lines: allow(unsupported) reject malformed primitive IR arity
        return Err(CodegenError::Unsupported(
            "CAR or CDR requires one operand".into(),
        ));
    };
    let slow = assembler.new_label();
    let nil = assembler.new_label();
    let done = assembler.new_label();

    load_slot(assembler, slots, *datum, FUNCTION_OBJECT)?;
    emit_sequence(
        assembler,
        [
            Inst::CmpRI(FUNCTION_OBJECT, 1),
            Inst::Jcc(Cond::E, nil),
            // Character immediates share the cons lowtag; combine both predicates before branching.
            Inst::MovRR(ENTRY, FUNCTION_OBJECT),
            Inst::ShiftImm(Shift::Shr, ENTRY, 32),
            Inst::Movsx(ENTRY, ENTRY, 32),
            Inst::Lea(ENTRY, Mem::base(ENTRY, -1)),
            Inst::MovRR(RETURN_VALUE, FUNCTION_OBJECT),
            Inst::BinRI(
                BinOp::And,
                RETURN_VALUE,
                (1_i32 << ncl_sys::LOWTAG_BITS) - 1,
            ),
            Inst::BinRI(BinOp::Xor, RETURN_VALUE, 1),
            Inst::Neg(RETURN_VALUE),
            Inst::BinRR(BinOp::Or, ENTRY, RETURN_VALUE),
            Inst::CmpRI(ENTRY, 0),
            Inst::Jcc(Cond::L, slow),
        ],
    )?;

    untag_function_object(assembler)?;
    let offset = if matches!(operation.prim, Prim::Cdr) {
        8
    } else {
        0
    };
    emit_sequence(
        assembler,
        [
            Inst::MovRM(FUNCTION_OBJECT, Mem::base(FUNCTION_OBJECT, offset)),
            Inst::Jmp(done),
        ],
    )?;

    assembler.bind(nil);
    load_immediate(
        assembler,
        FUNCTION_OBJECT,
        i64::from_ne_bytes(ncl_sys::Word::NIL.bits().to_ne_bytes()),
    )
    .and_then(|()| emit(assembler, Inst::Jmp(done)))?;

    assembler.bind(slow);
    let source_origin = operation
        .source_origin
        .map_or(-1, |location| i64::from(location.0));
    let expected_type_index = abi
        .constant_word_named(ConstantName::new(crate::TYPE_ERROR_EXPECTED_LIST))
        .and_then(|index| u32::try_from(index).ok())
        .map(ncl_ir::ConstantIndex)
        .ok_or_else(|| {
            CodegenError::Unsupported("LIST type-error constant is unavailable".into()) // check-added-lines: allow(unsupported) the code object must carry LIST for TYPE-ERROR
        })?;
    let checked = super::checked_call(assembler, context, |assembler| {
        let address = abi
            .runtime_address(RuntimeFunction::SignalTypeError)
            .map_err(|error| CodegenError::Unsupported(error.to_string()))?; // check-added-lines: allow(unsupported) report a missing signal entry in the runtime ABI
        let [datum_register, expected_register, origin_register, _] = ARGUMENT_REGISTERS;
        emit(assembler, Inst::MovRR(ARGUMENT_COUNT, THREAD_CONTEXT))
            .and_then(|()| load_slot(assembler, slots, *datum, datum_register))
            .and_then(|()| load_heap_constant(assembler, expected_type_index))
            .and_then(|()| emit(assembler, Inst::MovRR(expected_register, FUNCTION_OBJECT)))
            .and_then(|()| load_immediate(assembler, origin_register, source_origin))
            .and_then(|()| load_immediate(assembler, ENTRY, address.cast_signed()))
            .and_then(|()| emit_call(assembler))
    })?;
    emit(assembler, Inst::MovRR(FUNCTION_OBJECT, RETURN_VALUE))?;
    assembler.bind(done);
    if let Some(result) = operation.result {
        store_slot(assembler, slots, result, FUNCTION_OBJECT)?;
    }
    Ok(checked.site())
}

#[cfg(test)]
#[path = "checked_car_cdr_tests.rs"]
mod checked_car_cdr_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_x86_64_fixture::X86_64FixtureAbi;
    use ncl_asm_x86_64::Reg;
    use ncl_ir::ValueId;

    pub(super) fn empty_slots() -> ValueSlots {
        let function = ncl_ir::FunctionBuilder::new(
            ncl_ir::FunctionId(120),
            "malformed-primitive",
            Vec::new(),
            Vec::new(),
        )
        .finish();
        let allocation = crate::allocate(&function, crate::AllocationTarget::X86_64);
        ValueSlots {
            roots: crate::machine_verify::RootIndex::new(&allocation),
            allocation,
            outgoing_base: 0,
            callee_saved_base: 0,
            incoming_args_base: None,
        }
    }

    #[test]
    fn unchecked_fixnum_arithmetic_combines_both_operands() {
        let mut slots = empty_slots();
        slots.allocation.locations = vec![
            (ValueId(0), crate::Location::Register(Reg::Rbx as u16)),
            (ValueId(1), crate::Location::Register(Reg::R12 as u16)),
        ];
        for (prim, combine) in [(Prim::FixnumAdd, BinOp::Add), (Prim::FixnumSub, BinOp::Sub)] {
            let mut actual = Assembler::new();
            let lowered = lower_prim(
                &mut actual,
                &prim,
                &[ValueId(0), ValueId(1)],
                Some(ValueId(0)),
                &slots,
                &X86_64FixtureAbi,
            );
            assert_eq!(lowered, Ok(()), "{prim:?}");
            let mut expected = Assembler::new();
            let encoded = emit_sequence(
                &mut expected,
                [
                    Inst::MovRR(Reg::R10, Reg::Rbx),
                    Inst::MovRR(Reg::R11, Reg::R12),
                    Inst::BinRR(combine, Reg::R10, Reg::R11),
                    Inst::MovRR(Reg::Rbx, Reg::R10),
                ],
            );
            assert_eq!(encoded, Ok(()), "{prim:?}");
            assert_eq!(actual.bytes(), expected.bytes(), "{prim:?}");
        }
    }

    #[test]
    fn primitives_reject_values_without_a_location_and_may_drop_their_result() {
        let mut slots = empty_slots();
        slots.allocation.locations = vec![(ValueId(0), crate::Location::Spill(0))];
        let lower = |args: &[ValueId], result| {
            lower_prim(
                &mut Assembler::new(),
                &Prim::FixnumAdd,
                args,
                result,
                &slots,
                &X86_64FixtureAbi,
            )
        };
        let (known, unknown) = (ValueId(0), ValueId(9));
        let rejected = Err(CodegenError::UnknownValue(unknown));
        assert_eq!(lower(&[unknown, known], Some(known)), rejected);
        assert_eq!(lower(&[known, unknown], Some(known)), rejected);
        assert_eq!(lower(&[known, known], Some(unknown)), rejected);
        assert_eq!(lower(&[known, known], None), Ok(()));
    }

    #[test]
    fn malformed_primitive_operands_return_their_specific_errors() {
        let slots = empty_slots();
        let abi = X86_64FixtureAbi;
        let mut assembler = Assembler::new();
        assert!(matches!(
            lower_prim(&mut assembler, &Prim::FixnumAdd, &[], None, &slots, &abi,),
            Err(CodegenError::Unsupported(message)) if message == "primitive has no operands"
        ));

        assert!(matches!(
            lower_simple_vector_reference(&mut assembler, &[ValueId(0)], None, &slots,),
            Err(CodegenError::Unsupported(message)) if message == "simple-vector reference has no index operand"
        ));
        assert!(matches!(
            lower_simple_vector_set(&mut assembler, ValueId(0), &[], None, &slots, &abi,),
            Err(CodegenError::Unsupported(message)) if message == "aset has no index operand"
        ));
        assert!(matches!(
            lower_simple_vector_set(
                &mut assembler,
                ValueId(0),
                &[ValueId(0), ValueId(1)],
                None,
                &slots,
                &abi,
            ),
            Err(CodegenError::Unsupported(message)) if message == "aset has no value operand"
        ));
    }
}
