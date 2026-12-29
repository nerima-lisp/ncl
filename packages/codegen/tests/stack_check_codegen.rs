//! The control-stack check appears only when the runtime ABI asks for it.

#![expect(
    clippy::expect_used,
    reason = "The test builds valid IR, so an expect failure identifies a broken case."
)]

use ncl_codegen::{
    AbiError, ContextField, RuntimeAbi, RuntimeFunction, StackCheck, X86_64Abi,
    compile_function_aarch64, compile_function_x86_64,
};
use ncl_ir::{FunctionBuilder, OpKind, Param, Prim, Terminator, Ty};

struct Checked(Result<i32, AbiError>);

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
        self.0.map(|limit_offset| {
            Some(StackCheck {
                limit_offset,
                signal_address: 0x1000,
            })
        })
    }
}

fn identity() -> ncl_ir::Function {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(1),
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
        let checked = compile(&function, &Checked(Ok(64))).expect("checked");
        assert_eq!(
            checked.safepoint_maps.len(),
            unchecked.safepoint_maps.len() + 1
        );
        assert!(checked.code.len() > unchecked.code.len());
    }
}

/// A function that holds `values` live results at once, so its frame has at
/// least one slot for each of them.
fn wide(values: usize) -> ncl_ir::Function {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(2),
        "wide",
        vec![Param {
            name: "x".into(),
            ty: Ty::I64,
        }],
        vec![Ty::I64],
    );
    let results: Vec<_> = (0..values)
        .map(|_| {
            builder
                .push_op(OpKind::LoadArg { index: 0 }, &[Ty::I64])
                .expect("argument")[0]
        })
        .collect();
    let sum = results
        .iter()
        .copied()
        .reduce(|sum, value| {
            builder
                .push_op(
                    OpKind::Prim {
                        op: Prim::FixnumAdd,
                        args: vec![sum, value],
                        condition: None,
                    },
                    &[Ty::I64],
                )
                .expect("addition")[0]
        })
        .expect("at least one value");
    builder
        .terminate(Terminator::Return { values: vec![sum] })
        .expect("return");
    builder.finish()
}

#[test]
fn a_frame_beyond_an_add_immediate_is_still_checked() {
    let function = wide(600);
    for compile in [compile_function_x86_64, compile_function_aarch64] {
        let unchecked = compile(&function, &X86_64Abi).expect("unchecked");
        let checked = compile(&function, &Checked(Ok(64))).expect("checked");
        assert!(checked.code.len() > unchecked.code.len());
    }
}

#[test]
fn an_abi_that_cannot_give_the_check_stops_compilation() {
    let function = identity();
    let unavailable = Checked(Err(AbiError::UnsupportedStackCheck));
    for compile in [compile_function_x86_64, compile_function_aarch64] {
        let error = compile(&function, &unavailable).expect_err("no check");
        assert!(
            error
                .to_string()
                .contains("control-stack check is unavailable")
        );
    }
    // Negative, and past the reach of the scaled load.
    for offset in [-8, 40_000] {
        assert!(compile_function_aarch64(&function, &Checked(Ok(offset))).is_err());
    }
}
