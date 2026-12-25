use super::load_value;
use crate::{Allocation, Location};
use ncl_asm_aarch64::{Assembler, Inst, MemOperand, Reg, RegOrSp, Shift};
use ncl_ir::ValueId;

fn spilled(slots: &[u32]) -> Allocation {
    Allocation {
        intervals: Vec::new(),
        locations: slots
            .iter()
            .zip(0_u32..)
            .map(|(slot, value)| (ValueId(value), Location::Spill(*slot)))
            .collect(),
        location_index: crate::LocationIndex::default(),
        spill_words: slots.iter().max().map_or(0, |slot| slot + 1),
        safepoint_registers: std::collections::BTreeMap::new(),
        safepoint_values: std::collections::BTreeMap::new(),
        outgoing_base: 0,
        incoming_args_base: None,
    }
}

#[test]
fn spill_load_preserves_other_registers_at_offset_boundary() {
    for (slot, offset) in [(510, 4088_u16), (511, 4096)] {
        for register in [Reg(16), Reg(17)] {
            let allocation = spilled(&[slot]);
            let mut actual = Assembler::new();
            load_value(&mut actual, &allocation, ValueId(0), register).unwrap();
            let mut expected = Assembler::new();
            if offset <= 4095 {
                expected
                    .emit(&Inst::SubImm {
                        rd: register.into(),
                        rn: Reg(29).into(),
                        imm: offset,
                        shift: false,
                    })
                    .unwrap();
            } else {
                for instruction in ncl_asm_aarch64::mov_imm64(register, u64::from(offset)) {
                    expected.emit(&instruction).unwrap();
                }
                expected
                    .emit(&Inst::Sub {
                        rd: register.into(),
                        rn: Reg(29).into(),
                        rm: register,
                        shift: Shift::Lsl(0),
                    })
                    .unwrap();
            }
            expected
                .emit(&Inst::Ldr {
                    rt: register,
                    mem: MemOperand::Unscaled {
                        base: RegOrSp::Reg(register),
                        offset: 0,
                    },
                })
                .unwrap();
            assert_eq!(
                actual.finish().unwrap().bytes,
                expected.finish().unwrap().bytes,
                "slot {slot}, register {register:?}"
            );
        }
    }
}

#[test]
fn large_spills_reach_binary_operations_without_clobbering_left_operand() {
    use ncl_ir::{Compare, FunctionBuilder, FunctionId, Op, OpKind, Prim, Terminator};
    use std::collections::HashMap;

    let mut builder = FunctionBuilder::new(FunctionId(999), "spill", Vec::new(), Vec::new());
    builder
        .terminate(Terminator::Return { values: Vec::new() })
        .unwrap();
    let function = builder.finish();
    let allocation = spilled(&[511, 512]);
    let labels = HashMap::new();
    let context = super::CallCheckContext {
        function: &function,
        block: ncl_ir::BlockId(0),
        body_bytes: 0,
        labels: &labels,
    };
    let abi = crate::tests_aarch64::Aarch64FixtureAbi::default();
    let ops = [
        OpKind::Store {
            address: ValueId(0),
            value: ValueId(1),
        },
        OpKind::Compare {
            op: Compare::Eq,
            left: ValueId(0),
            right: ValueId(1),
        },
        OpKind::Prim {
            op: Prim::FixnumAdd,
            args: vec![ValueId(0), ValueId(1)],
            condition: None,
        },
    ];
    let mut prefix = Assembler::new();
    for (register, offset) in [(Reg(16), 4096), (Reg(17), 4104)] {
        for instruction in ncl_asm_aarch64::mov_imm64(register, offset) {
            prefix.emit(&instruction).unwrap();
        }
        prefix
            .emit(&Inst::Sub {
                rd: register.into(),
                rn: Reg(29).into(),
                rm: register,
                shift: Shift::Lsl(0),
            })
            .unwrap();
        prefix
            .emit(&Inst::Ldr {
                rt: register,
                mem: MemOperand::Unscaled {
                    base: register.into(),
                    offset: 0,
                },
            })
            .unwrap();
    }
    let prefix = prefix.finish().unwrap().bytes;
    for kind in ops {
        let mut assembler = Assembler::new();
        let op = Op {
            results: Vec::new(),
            kind,
            loc: None,
        };
        super::ops::lower_op(&mut assembler, &op, &function, &allocation, &abi, &context).unwrap();
        assert!(assembler.finish().unwrap().bytes.starts_with(&prefix));
    }
}

#[test]
fn named_call_preserves_symbol_while_loading_spilled_closure() {
    let abi = crate::tests_aarch64::Aarch64FixtureAbi::default();
    let allocation = spilled(&[511, 512]);
    let mut actual = Assembler::new();
    super::calls::lower_closure_call(
        &mut actual,
        ValueId(1),
        &[ValueId(0)],
        &allocation,
        Some(ValueId(0)),
        &abi,
    )
    .unwrap();
    let mut expected = Assembler::new();
    for (register, offset) in [(Reg(16), 4096), (Reg(17), 4104)] {
        for instruction in ncl_asm_aarch64::mov_imm64(register, offset) {
            expected.emit(&instruction).unwrap();
        }
        expected
            .emit(&Inst::Sub {
                rd: register.into(),
                rn: Reg(29).into(),
                rm: register,
                shift: Shift::Lsl(0),
            })
            .unwrap();
        expected
            .emit(&Inst::Ldr {
                rt: register,
                mem: MemOperand::Unscaled {
                    base: register.into(),
                    offset: 0,
                },
            })
            .unwrap();
    }
    assert!(
        actual
            .finish()
            .unwrap()
            .bytes
            .starts_with(&expected.finish().unwrap().bytes)
    );
}

#[test]
fn spill_addresses_need_a_value_with_a_spill_slot() {
    let mut allocation = spilled(&[0]);
    allocation
        .locations
        .push((ValueId(1), Location::Register(19)));
    let mut assembler = Assembler::new();
    assert_eq!(
        super::load_spill_address(&mut assembler, &allocation, ValueId(2), Reg(16)),
        Err(crate::CodegenError::UnknownValue(ValueId(2)))
    );
    assert!(matches!(
        super::load_spill_address(&mut assembler, &allocation, ValueId(1), Reg(16)),
        Err(crate::CodegenError::Unsupported(message)) if message == "register value has no spill slot"
    ));
    assert!(assembler.finish().unwrap().bytes.is_empty());
}
