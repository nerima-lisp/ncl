//! Single-binding runtime entry selection on both code generators.

use std::cell::Cell;

use ncl_codegen::{
    Aarch64Abi, AbiError, ContextField, RuntimeAbi, RuntimeFunction, compile_function_aarch64,
    compile_function_x86_64,
};
use ncl_ir::{
    BlockId, Constant, Convert, Function, FunctionBuilder, FunctionId, HandlerKind, HandlerRegion,
    HandlerRegionId, OpKind, Terminator, Ty,
};

#[derive(Default)]
struct BindingAbi {
    entered: Cell<bool>,
    entered_progv: Cell<bool>,
    left: Cell<bool>,
    reject_progv: bool,
}

impl RuntimeAbi for BindingAbi {
    fn builtin_address(&self, identifier: ncl_object::BuiltinIdentifier) -> Result<u64, AbiError> {
        Aarch64Abi.builtin_address(identifier)
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, AbiError> {
        Aarch64Abi.field_offset(field)
    }

    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, AbiError> {
        if function == RuntimeFunction::EnterProgv && self.reject_progv {
            return Err(AbiError::UnsupportedRuntimeFunction(function));
        }
        if function == RuntimeFunction::EnterSingleBinding {
            self.entered.set(true);
        }
        if function == RuntimeFunction::EnterProgv {
            self.entered_progv.set(true);
        }
        if function == RuntimeFunction::LeaveProgv {
            self.left.set(true);
        }
        Ok(0x1000)
    }
}

fn binding_function() -> Result<Function, Box<dyn std::error::Error>> {
    let mut builder = FunctionBuilder::new(FunctionId(1), "single-binding", Vec::new(), Vec::new());
    let nil = builder.add_constant(Constant::Nil);
    let number = builder.add_constant(Constant::Fixnum(27));
    let symbol = builder.push_op(OpKind::Const { result: nil }, &[Ty::Word])?[0];
    let integer = builder.push_op(OpKind::Const { result: number }, &[Ty::I64])?[0];
    let value = builder.push_op(
        OpKind::Convert {
            op: Convert::I64ToWord,
            value: integer,
        },
        &[Ty::Word],
    )?[0];
    let region = HandlerRegionId(0);
    builder.push_op(OpKind::EnterHandler { region }, &[])?;
    builder.push_op(OpKind::LeaveHandler { region }, &[])?;
    builder.terminate(Terminator::Return { values: Vec::new() })?;
    let handler = builder.create_block(Vec::new());
    builder.terminate(Terminator::Return { values: Vec::new() })?;
    builder.add_handler_region(HandlerRegion {
        id: region,
        kind: HandlerKind::SingleBinding,
        protected: vec![BlockId(0)],
        handler,
        cleanup: None,
        catch_tag: None,
        binding_targets: vec![symbol, value],
        depth: 0,
        parent: None,
    });
    Ok(builder.finish())
}

#[test]
fn both_targets_select_the_single_binding_entry() -> Result<(), Box<dyn std::error::Error>> {
    let function = binding_function()?;
    let arm = BindingAbi::default();
    compile_function_aarch64(&function, &arm)?;
    assert!(arm.entered.get() && arm.left.get());
    let x86 = BindingAbi::default();
    compile_function_x86_64(&function, &x86)?;
    assert!(x86.entered.get() && x86.left.get());
    Ok(())
}

#[test]
fn both_targets_keep_the_progv_entry() -> Result<(), Box<dyn std::error::Error>> {
    let mut function = binding_function()?;
    function.handler_regions[0].kind = HandlerKind::Progv;
    let arm = BindingAbi::default();
    compile_function_aarch64(&function, &arm)?;
    assert!(arm.entered_progv.get() && arm.left.get());
    assert!(!arm.entered.get());
    let x86 = BindingAbi::default();
    compile_function_x86_64(&function, &x86)?;
    assert!(x86.entered_progv.get() && x86.left.get());
    assert!(!x86.entered.get());
    Ok(())
}

#[test]
fn both_targets_report_an_unavailable_progv_entry() -> Result<(), Box<dyn std::error::Error>> {
    let mut function = binding_function()?;
    function.handler_regions[0].kind = HandlerKind::Progv;
    let abi = BindingAbi {
        reject_progv: true,
        ..BindingAbi::default()
    };
    assert!(compile_function_aarch64(&function, &abi).is_err());
    assert!(compile_function_x86_64(&function, &abi).is_err());
    Ok(())
}
