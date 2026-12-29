//! Native execution of fixnum multiplication.
#![cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#![expect(clippy::expect_used, reason = "test fixture construction")]

use ncl_ir::{Convert, FunctionBuilder, OpKind, Param, Prim, Terminator, Ty};
use ncl_sys::{Thread, Word, alloc_code, invoke_entry, publish_code, write_code};

#[test]
fn multiplication_preserves_the_fixnum_tag() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(900),
        "multiply",
        vec![
            Param {
                name: "left".into(),
                ty: Ty::Word,
            },
            Param {
                name: "right".into(),
                ty: Ty::Word,
            },
        ],
        vec![Ty::Word],
    );
    let mut args = Vec::new();
    for index in 0..2 {
        let word = builder
            .push_op(OpKind::LoadArg { index }, &[Ty::Word])
            .expect("argument")[0];
        let value = builder
            .push_op(
                OpKind::Convert {
                    op: Convert::WordToI64,
                    value: word,
                },
                &[Ty::I64],
            )
            .expect("unbox")[0];
        args.push(value);
    }
    let result = builder
        .push_op(
            OpKind::Prim {
                op: Prim::FixnumMul,
                args,
                condition: None,
            },
            &[Ty::I64],
        )
        .expect("multiply")[0];
    let word = builder
        .push_op(
            OpKind::Convert {
                op: Convert::I64ToWord,
                value: result,
            },
            &[Ty::Word],
        )
        .expect("box")[0];
    builder
        .terminate(Terminator::Return { values: vec![word] })
        .expect("return");
    #[cfg(target_arch = "aarch64")]
    let compiled =
        ncl_codegen::compile_function_aarch64(&builder.finish(), &ncl_codegen::Aarch64Abi)
            .expect("compile");
    #[cfg(target_arch = "x86_64")]
    let compiled = ncl_codegen::compile_function_x86_64(&builder.finish(), &ncl_codegen::X86_64Abi)
        .expect("compile");
    let mut code = alloc_code(compiled.code.len()).expect("allocate");
    write_code(&mut code, 0, &compiled.code).expect("write");
    publish_code(&mut code).expect("publish");
    let mut thread = Thread::new();
    for (left, right, product) in [(2, 3, 6), (-2, 3, -6), (0, -7, 0)] {
        let (value, count) = invoke_entry(
            &code,
            compiled.entry_offset as usize,
            &raw mut thread,
            2,
            [Word::fixnum(left).bits(), Word::fixnum(right).bits(), 0, 0],
            0,
        );
        assert_eq!(value, Word::fixnum(product).bits(), "{left} * {right}");
        assert_eq!(count, 1);
    }
}

#[test]
fn fixed_template_emits_fixnum_operations() {
    use ncl_asm_x86_64::{Assembler, BinOp, Cond, Inst, Reg, Shift};
    use ncl_ir::Constant;

    for (prim, result_type, instructions) in [
        (
            Prim::FixnumAdd,
            Ty::I64,
            vec![Inst::BinRR(BinOp::Add, Reg::R10, Reg::R11)],
        ),
        (
            Prim::FixnumSub,
            Ty::I64,
            vec![Inst::BinRR(BinOp::Sub, Reg::R10, Reg::R11)],
        ),
        (
            Prim::FixnumMul,
            Ty::I64,
            vec![
                Inst::ShiftImm(Shift::Sar, Reg::R11, 1),
                Inst::ImulRR(Reg::R10, Reg::R11),
            ],
        ),
        (
            Prim::FixnumEq,
            Ty::Bool,
            vec![
                Inst::CmpRR(Reg::R10, Reg::R11),
                Inst::Setcc(Cond::E, Reg::R10),
            ],
        ),
        (
            Prim::FixnumLt,
            Ty::Bool,
            vec![
                Inst::CmpRR(Reg::R10, Reg::R11),
                Inst::Setcc(Cond::L, Reg::R10),
            ],
        ),
        (
            Prim::FixnumLe,
            Ty::Bool,
            vec![
                Inst::CmpRR(Reg::R10, Reg::R11),
                Inst::Setcc(Cond::Le, Reg::R10),
            ],
        ),
    ] {
        let mut builder = FunctionBuilder::new(
            ncl_ir::FunctionId(901),
            "arithmetic",
            Vec::new(),
            vec![result_type],
        );
        let mut args = Vec::new();
        for value in [2, -3] {
            let constant = builder.add_constant(Constant::Fixnum(value));
            args.push(
                builder
                    .push_op(OpKind::Const { result: constant }, &[Ty::I64])
                    .expect("constant")[0],
            );
        }
        let result = builder
            .push_op(
                OpKind::Prim {
                    op: prim,
                    args,
                    condition: None,
                },
                &[result_type],
            )
            .expect("primitive")[0];
        builder
            .terminate(Terminator::Return {
                values: vec![result],
            })
            .expect("return");
        let compiled = ncl_codegen::compile_function(&builder.finish(), &ncl_codegen::X86_64Abi)
            .expect("compile");
        let mut assembler = Assembler::new();
        for instruction in instructions {
            assembler.emit(&instruction).expect("encode");
        }
        assert!(
            compiled
                .code
                .windows(assembler.bytes().len())
                .any(|bytes| bytes == assembler.bytes())
        );
    }
}
