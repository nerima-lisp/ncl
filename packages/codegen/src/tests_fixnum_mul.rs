use super::*;
use ncl_asm_x86_64::{Assembler, Inst, Reg, Shift};

#[test]
fn fixed_template_multiply_untags_one_operand() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(901),
        "multiply",
        Vec::new(),
        vec![Ty::I64],
    );
    let mut args = Vec::new();
    for value in [2, -3] {
        let constant = builder.add_constant(Constant::Fixnum(value));
        let result = builder.push_op(OpKind::Const { result: constant }, &[Ty::I64]);
        assert!(result.is_ok());
        let Ok(values) = result else { return };
        args.push(values[0]);
    }
    let result = builder.push_op(
        OpKind::Prim {
            op: ncl_ir::Prim::FixnumMul,
            args,
            condition: None,
        },
        &[Ty::I64],
    );
    assert!(result.is_ok());
    let Ok(values) = result else { return };
    assert!(
        builder
            .terminate(Terminator::Return {
                values: vec![values[0]]
            })
            .is_ok()
    );
    let compiled = assert_compiles(&builder.finish());
    let mut assembler = Assembler::new();
    assert!(
        assembler
            .emit(&Inst::ShiftImm(Shift::Sar, Reg::R11, 1))
            .is_ok()
    );
    assert!(assembler.emit(&Inst::ImulRR(Reg::R10, Reg::R11)).is_ok());
    assert!(
        compiled
            .code
            .windows(assembler.bytes().len())
            .any(|bytes| bytes == assembler.bytes())
    );
}
