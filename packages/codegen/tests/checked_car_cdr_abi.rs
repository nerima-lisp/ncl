//! Verify checked cons lowering rejects an incomplete runtime ABI.

use ncl_codegen::{AbiError, CodegenError, ContextField, RuntimeAbi, RuntimeFunction};
use ncl_ir::{Constant, FunctionBuilder, FunctionId, OpKind, Param, Prim, Terminator, Ty};

struct MissingSignal;

impl RuntimeAbi for MissingSignal {
    fn builtin_address(&self, _: ncl_object::BuiltinIdentifier) -> Result<u64, AbiError> {
        Ok(0x1000)
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, AbiError> {
        let layout = ncl_sys::thread_layout();
        let offset = match field {
            ContextField::SafepointRequest => layout.safepoint_request,
            ContextField::MultipleValueArea => layout.mv,
            ContextField::Pending => layout.pending,
            ContextField::RuntimeErrorFlags => layout.runtime_error_flags,
            ContextField::MultipleValueCount => layout.mv_count,
            _ => return Err(AbiError::UnsupportedContextField(field)),
        };
        i32::try_from(offset).map_err(|_| AbiError::UnsupportedContextField(field))
    }

    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, AbiError> {
        if function == RuntimeFunction::SignalTypeError {
            Err(AbiError::UnsupportedRuntimeFunction(function))
        } else {
            Ok(0x1000)
        }
    }

    fn constant_word(&self, name: &str) -> Option<i64> {
        (name == ncl_codegen::TYPE_ERROR_EXPECTED_LIST).then_some(0)
    }
}

struct InvalidListIndex(i64);

impl RuntimeAbi for InvalidListIndex {
    fn builtin_address(&self, identifier: ncl_object::BuiltinIdentifier) -> Result<u64, AbiError> {
        MissingSignal.builtin_address(identifier)
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, AbiError> {
        MissingSignal.field_offset(field)
    }

    fn runtime_address(&self, _function: RuntimeFunction) -> Result<u64, AbiError> {
        Ok(0x1000)
    }

    fn constant_word(&self, name: &str) -> Option<i64> {
        (name == ncl_codegen::TYPE_ERROR_EXPECTED_LIST).then_some(self.0)
    }
}

#[test]
fn car_and_cdr_reject_invalid_runtime_abi_on_both_targets() -> Result<(), Box<dyn std::error::Error>>
{
    for prim in [Prim::Car, Prim::Cdr] {
        let mut builder = FunctionBuilder::new(
            FunctionId(1),
            "checked-cons",
            vec![Param {
                name: "datum".into(),
                ty: Ty::Word,
            }],
            vec![Ty::Word],
        );
        builder.add_constant(Constant::Symbol {
            package: "COMMON-LISP".into(),
            name: "LIST".into(),
        });
        let datum = builder.push_op(OpKind::LoadArg { index: 0 }, &[Ty::Word])?[0];
        let result = builder.push_op(
            OpKind::Prim {
                op: prim,
                args: vec![datum],
                condition: None,
            },
            &[Ty::Word],
        )?[0];
        builder.terminate(Terminator::Return {
            values: vec![result],
        })?;
        let function = builder.finish();
        for index in [-1, i64::from(u32::MAX) + 1] {
            let abi = InvalidListIndex(index);
            for result in [
                ncl_codegen::compile_function_aarch64(&function, &abi),
                ncl_codegen::compile_function_x86_64(&function, &abi),
            ] {
                assert!(matches!(
                    result,
                    Err(CodegenError::Unsupported(message))
                        if message == "LIST type-error constant is unavailable"
                ));
            }
        }
        for result in [
            ncl_codegen::compile_function_aarch64(&function, &MissingSignal),
            ncl_codegen::compile_function_x86_64(&function, &MissingSignal),
        ] {
            assert!(
                matches!(result, Err(CodegenError::Unsupported(message)) if message.contains("SignalTypeError"))
            );
        }
    }
    Ok(())
}
