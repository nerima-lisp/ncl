//! Single-binding runtime entry selection on both code generators.

use std::cell::Cell;

use ncl_codegen::{
    Aarch64Abi, AbiError, CodegenError, ContextField, RuntimeAbi, RuntimeFunction,
    compile_function_aarch64, compile_function_x86_64,
};
use ncl_ir::{
    BlockId, Constant, Convert, Function, FunctionBuilder, FunctionId, HandlerKind, HandlerRegion,
    HandlerRegionId, OpKind, Terminator, Ty,
};

#[derive(Default)]
struct BindingAbi {
    entered: Cell<bool>,
    entered_progv: Cell<bool>,
    entered_value_cell: Cell<bool>,
    left: Cell<bool>,
    reject_progv: bool,
    reject_value_cell: bool,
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
        if function == RuntimeFunction::MakeValueCell && self.reject_value_cell {
            return Err(AbiError::UnsupportedRuntimeFunction(function));
        }
        if function == RuntimeFunction::EnterSingleBinding {
            self.entered.set(true);
        }
        if function == RuntimeFunction::EnterProgv {
            self.entered_progv.set(true);
        }
        if function == RuntimeFunction::MakeValueCell {
            self.entered_value_cell.set(true);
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
    for error in [
        compile_function_aarch64(&function, &abi).err(),
        compile_function_x86_64(&function, &abi).err(),
    ] {
        assert!(
            matches!(error, Some(CodegenError::Unsupported(message)) if message.contains("EnterProgv"))
        );
    }
    Ok(())
}

#[test]
fn value_cell_lowering_uses_the_runtime_entry_and_propagates_its_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let mut builder = FunctionBuilder::new(FunctionId(2), "value-cell", Vec::new(), vec![Ty::Word]);
    let nil = builder.add_constant(Constant::Nil);
    let value = builder.push_op(OpKind::Const { result: nil }, &[Ty::Word])?[0];
    let cell = builder.push_op(OpKind::MakeValueCell { value }, &[Ty::Word])?[0];
    builder.terminate(Terminator::Return { values: vec![cell] })?;
    let function = builder.finish();
    let arm = BindingAbi::default();
    compile_function_aarch64(&function, &arm)?;
    assert!(arm.entered_value_cell.get());
    let x86 = BindingAbi::default();
    compile_function_x86_64(&function, &x86)?;
    assert!(x86.entered_value_cell.get());
    let unavailable = BindingAbi {
        reject_value_cell: true,
        ..BindingAbi::default()
    };
    for error in [
        compile_function_aarch64(&function, &unavailable).err(),
        compile_function_x86_64(&function, &unavailable).err(),
    ] {
        assert!(
            matches!(error, Some(CodegenError::Unsupported(message)) if message.contains("MakeValueCell"))
        );
    }
    Ok(())
}
