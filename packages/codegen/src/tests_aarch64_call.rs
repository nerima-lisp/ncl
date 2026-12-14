#![expect(
    clippy::expect_used,
    reason = "AArch64 call fixtures are constructed to be valid, so expect failures identify broken test setup without adding uncovered fallback branches."
)]

use super::*;

#[test]
fn aarch64_call_with_five_arguments_reserves_and_roots_rest_area() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(33),
        "aarch64-five-argument-call",
        vec![
            ncl_ir::Param {
                name: "callee".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "first".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "second".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "third".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "fourth".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "fifth".into(),
                ty: Ty::Word,
            },
        ],
        vec![Ty::Word],
    );
    let argc = builder.add_constant(Constant::Fixnum(5));
    let argc = builder
        .push_op(OpKind::Const { result: argc }, &[Ty::I64])
        .expect("argc constant lowers")
        .first()
        .copied()
        .expect("argc constant produces a value");
    let argc = builder
        .push_op(
            OpKind::Convert {
                op: ncl_ir::Convert::I64ToWord,
                value: argc,
            },
            &[Ty::Word],
        )
        .expect("argc conversion lowers")
        .first()
        .copied()
        .expect("argc conversion produces a value");
    let result = builder
        .push_op(
            OpKind::Call {
                function: ncl_ir::ValueId(0),
                args: vec![
                    argc,
                    ncl_ir::ValueId(1),
                    ncl_ir::ValueId(2),
                    ncl_ir::ValueId(3),
                    ncl_ir::ValueId(4),
                    ncl_ir::ValueId(5),
                ],
            },
            &[Ty::Word],
        )
        .expect("call lowers")
        .first()
        .copied()
        .expect("call produces a value");
    builder
        .terminate(Terminator::Return {
            values: vec![result],
        })
        .expect("return terminator lowers");

    let compiled = compile_function_aarch64(&builder.finish(), &Aarch64FixtureAbi::default())
        .expect("five-argument call compiles");
    assert!(compiled.frame_size >= 48, "rest area was not reserved");
    let map = compiled
        .safepoint_maps
        .first()
        .expect("call safepoint map was emitted");
    let rest_roots = map.bitmap.get(1).expect("outgoing roots were represented");
    assert_eq!(*rest_roots & 0b1100, 0b1100, "rest roots were marked");
}

#[test]
fn aarch64_call_with_many_arguments_encodes() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(36),
        "aarch64-many-argument-call",
        vec![
            ncl_ir::Param {
                name: "callee".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "argc".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "argument".into(),
                ty: Ty::Word,
            },
        ],
        vec![Ty::Word],
    );
    let mut args = vec![ncl_ir::ValueId(1)];
    args.extend(std::iter::repeat_n(ncl_ir::ValueId(2), 50));
    let result = builder
        .push_op(
            OpKind::Call {
                function: ncl_ir::ValueId(0),
                args,
            },
            &[Ty::Word],
        )
        .expect("call lowers")
        .first()
        .copied()
        .expect("call produces a value");
    builder
        .terminate(Terminator::Return {
            values: vec![result],
        })
        .expect("return lowers");
    let function = builder.finish();
    compile_function_aarch64(&function, &Aarch64FixtureAbi::default())
        .expect("50-argument AArch64 call compiles");
    crate::compile_function_x86_64(&function, &crate::tests_x86_64_fixture::X86_64FixtureAbi)
        .expect("50-argument x86-64 call compiles");
}

#[test]
fn large_frame_stack_adjustment_covers_all_return_forms() {
    use ncl_asm_aarch64::{Inst, Reg, RegOrSp, Shift};

    for kind in 0..3 {
        let mut builder = FunctionBuilder::new(
            ncl_ir::FunctionId(37),
            "large-frame-exits",
            Vec::new(),
            vec![Ty::Word],
        );
        let mut values = Vec::new();
        for _ in 0..520 {
            let constant = builder.add_constant(Constant::Nil);
            values.push(
                builder
                    .push_op(OpKind::Const { result: constant }, &[Ty::Word])
                    .expect("constant")[0],
            );
        }
        builder.push_op(OpKind::Safepoint, &[]).expect("safepoint");
        for value in &values {
            builder
                .push_op(
                    OpKind::SetMultipleValues {
                        values: vec![*value],
                    },
                    &[],
                )
                .expect("live value");
        }
        let terminator = match kind {
            0 => Terminator::Return {
                values: vec![values[0]],
            },
            1 => Terminator::CallReturn {
                function: values[0],
                args: vec![values[1]],
            },
            _ => Terminator::TailCall {
                function: values[0],
                args: vec![values[1]],
            },
        };
        builder.terminate(terminator).expect("terminator");
        let compiled = compile_function_aarch64(&builder.finish(), &Aarch64FixtureAbi::default())
            .expect("large frame compiles");
        assert!(compiled.frame_size > 4096);
        let prologue = encode_aarch64([
            Inst::Sub {
                rd: RegOrSp::Reg(Reg(16)),
                rn: RegOrSp::Reg(Reg(29)),
                rm: Reg(16),
                shift: Shift::Lsl(0),
            },
            Inst::Mov {
                rd: RegOrSp::Sp,
                rn: RegOrSp::Reg(Reg(16)),
            },
        ]);
        assert_code_contains_aarch64(&compiled.code, &prologue, "large frame adjusts SP");
        let branch = if kind == 2 {
            Inst::Br { rn: Reg(17) }
        } else {
            Inst::Ret { rn: Reg(30) }
        };
        let epilogue = encode_aarch64([
            Inst::Mov {
                rd: RegOrSp::Sp,
                rn: RegOrSp::Reg(Reg(29)),
            },
            Inst::Ldp {
                rt: Reg(29),
                rt2: Reg(30),
                mem: ncl_asm_aarch64::MemOperand::PostIndex {
                    base: RegOrSp::Sp,
                    offset: 32,
                },
            },
            branch,
        ]);
        if kind == 0 {
            assert_code_contains_aarch64(&compiled.code, &epilogue, "large return restores SP");
        } else {
            assert!(
                compiled.code.ends_with(&epilogue),
                "large call exit restores SP"
            );
        }
    }
}

#[test]
fn aarch64_closure_call_acquire_loads_function_entry() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(34),
        "aarch64-acquire-function-entry",
        vec![
            ncl_ir::Param {
                name: "callee".into(),
                ty: Ty::Word,
            },
            ncl_ir::Param {
                name: "argc".into(),
                ty: Ty::Word,
            },
        ],
        vec![Ty::Word],
    );
    let result = builder
        .push_op(
            OpKind::CallClosure {
                closure: ncl_ir::ValueId(0),
                args: vec![ncl_ir::ValueId(1)],
                named_symbol: None,
            },
            &[Ty::Word],
        )
        .expect("closure call lowers")
        .first()
        .copied()
        .expect("closure call produces a value");
    builder
        .terminate(Terminator::Return {
            values: vec![result],
        })
        .expect("return terminator lowers");

    let compiled = compile_function_aarch64(&builder.finish(), &Aarch64FixtureAbi::default())
        .expect("closure call compiles");
    let expected = encode_aarch64([
        ncl_asm_aarch64::Inst::AddImm {
            rd: ncl_asm_aarch64::RegOrSp::Reg(ncl_asm_aarch64::Reg(17)),
            rn: ncl_asm_aarch64::RegOrSp::Reg(ncl_asm_aarch64::Reg(17)),
            imm: 8,
            shift: false,
        },
        ncl_asm_aarch64::Inst::Ldar {
            rt: ncl_asm_aarch64::Reg(17),
            rn: ncl_asm_aarch64::Reg(17),
        },
        ncl_asm_aarch64::Inst::AsrImm {
            rd: ncl_asm_aarch64::Reg(17),
            rn: ncl_asm_aarch64::Reg(17),
            amount: 1,
        },
    ]);
    assert_code_contains_aarch64(
        &compiled.code,
        &expected,
        "closure call acquire-loads the function entry before decoding it",
    );
}

#[test]
fn aarch64_function_cell_field_load_uses_acquire() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(35),
        "aarch64-function-cell-load",
        vec![ncl_ir::Param {
            name: "symbol".into(),
            ty: Ty::Word,
        }],
        vec![Ty::Word],
    );
    let field = u32::try_from(ncl_object::symbol_offset::FUNCTION)
        .expect("function-cell field offset fits in IR");
    let value = builder
        .push_op(
            OpKind::LoadField {
                object: ncl_ir::ValueId(0),
                field,
            },
            &[Ty::Word],
        )
        .expect("function-cell field load lowers")
        .first()
        .copied()
        .expect("function-cell field load produces a value");
    builder
        .terminate(Terminator::Return {
            values: vec![value],
        })
        .expect("return terminator lowers");

    let compiled = compile_function_aarch64(&builder.finish(), &Aarch64FixtureAbi::default())
        .expect("function-cell field load compiles");
    let offset = u16::try_from((ncl_object::symbol_offset::FUNCTION + 1) * 8)
        .expect("function-cell byte offset fits in an AArch64 instruction");
    let expected = encode_aarch64([
        ncl_asm_aarch64::Inst::AndImm {
            rd: ncl_asm_aarch64::Reg(16),
            rn: ncl_asm_aarch64::Reg(16),
            imm: !ncl_sys::LOWTAG_MASK,
        },
        ncl_asm_aarch64::Inst::AddImm {
            rd: ncl_asm_aarch64::RegOrSp::Reg(ncl_asm_aarch64::Reg(16)),
            rn: ncl_asm_aarch64::RegOrSp::Reg(ncl_asm_aarch64::Reg(16)),
            imm: offset,
            shift: false,
        },
        ncl_asm_aarch64::Inst::Ldar {
            rt: ncl_asm_aarch64::Reg(16),
            rn: ncl_asm_aarch64::Reg(16),
        },
    ]);
    assert_code_contains_aarch64(
        &compiled.code,
        &expected,
        "function-cell LoadField forms its address and uses LDAR",
    );
}
