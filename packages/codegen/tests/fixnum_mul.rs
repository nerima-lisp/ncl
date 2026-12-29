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
