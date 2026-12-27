//! The control-stack check appears only when the runtime ABI asks for it.

#![expect(
    clippy::expect_used,
    reason = "The test builds valid IR, so an expect failure identifies a broken case."
)]

use ncl_codegen::{
    AbiError, ContextField, RuntimeAbi, RuntimeFunction, StackCheck, X86_64Abi,
    compile_function_aarch64, compile_function_x86_64,
};
use ncl_ir::{FunctionBuilder, FunctionId, OpKind, Param, Terminator, Ty};

struct Checked;

impl RuntimeAbi for Checked {
    fn builtin_address(&self, identifier: ncl_object::BuiltinIdentifier) -> Result<u64, AbiError> {
        X86_64Abi.builtin_address(identifier)
    }
    fn field_offset(&self, field: ContextField) -> Result<i32, AbiError> {
        X86_64Abi.field_offset(field)
    }
    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, AbiError> {
        X86_64Abi.runtime_address(function)
    }
    fn stack_check(&self) -> Result<Option<StackCheck>, AbiError> {
        Ok(Some(StackCheck {
            limit_offset: 64,
            signal_address: 0x1000,
        }))
    }
}

fn identity() -> ncl_ir::Function {
    let mut builder = FunctionBuilder::new(
        FunctionId(0),
        "identity",
        vec![Param {
            name: "x".into(),
            ty: Ty::I64,
        }],
        vec![Ty::I64],
    );
    let value = builder
        .push_op(OpKind::LoadArg { index: 0 }, &[Ty::I64])
        .expect("argument")[0];
    builder
        .terminate(Terminator::Return {
            values: vec![value],
        })
        .expect("return");
    builder.finish()
}

#[test]
fn a_checking_abi_adds_one_call_with_a_safepoint_map_on_each_target() {
    let function = identity();
    for compile in [compile_function_x86_64, compile_function_aarch64] {
        let unchecked = compile(&function, &X86_64Abi).expect("unchecked");
        let checked = compile(&function, &Checked).expect("checked");
        assert_eq!(
            checked.safepoint_maps.len(),
            unchecked.safepoint_maps.len() + 1
        );
        assert!(checked.code.len() > unchecked.code.len());
    }
}
