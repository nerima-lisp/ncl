use super::*;
use ncl_asm_aarch64::{Assembler, Inst, Reg, RegOrSp};

/// Resolves the undefined-function runtime entry to a caller-supplied stub.
struct NamedAbi(u64);

impl RuntimeAbi for NamedAbi {
    fn builtin_address(
        &self,
        id: ncl_object::BuiltinIdentifier,
    ) -> Result<u64, ncl_codegen::AbiError> {
        BuiltinAbi.builtin_address(id)
    }

    fn field_offset(&self, field: ContextField) -> Result<i32, ncl_codegen::AbiError> {
        BuiltinAbi.field_offset(field)
    }

    fn runtime_address(&self, function: RuntimeFunction) -> Result<u64, ncl_codegen::AbiError> {
        if function == RuntimeFunction::UndefinedFunction {
            Ok(self.0)
        } else {
            BuiltinAbi.runtime_address(function)
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Case {
    StoreField,
    Compare,
    FixnumAdd,
    NamedCall,
}

fn emit_case(
    builder: &mut FunctionBuilder,
    case: Case,
    left: ncl_ir::ValueId,
    right: ncl_ir::ValueId,
    argc: ncl_ir::ValueId,
) -> ncl_ir::ValueId {
    match case {
        Case::StoreField => {
            builder
                .push_op(
                    OpKind::StoreField {
                        object: left,
                        field: 0,
                        value: right,
                    },
                    &[],
                )
                .expect("store");
            right
        }
        Case::Compare => builder
            .push_op(
                OpKind::Compare {
                    op: Compare::Eq,
                    left,
                    right,
                },
                &[Ty::Bool],
            )
            .expect("compare")[0],
        Case::FixnumAdd => {
            let sum = builder
                .push_op(
                    OpKind::Prim {
                        op: Prim::FixnumAdd,
                        args: vec![left, right],
                        condition: None,
                    },
                    &[Ty::I64],
                )
                .expect("add")[0];
            convert(builder, Convert::I64ToWord, sum, Ty::Word)
        }
        Case::NamedCall => builder
            .push_op(
                OpKind::CallClosure {
                    closure: right,
                    args: vec![argc],
                    named_symbol: Some(left),
                },
                &[Ty::Word],
            )
            .expect("named call")[0],
    }
}

/// Builds a function whose two operands spill past the 4095-byte offset limit
/// and then feed `case`, so the operand loads must not disturb x16 or x17.
fn build(case: Case, id: u32) -> ncl_ir::Function {
    let params = ["left", "right"]
        .map(|name| Param {
            name: name.into(),
            ty: Ty::Word,
        })
        .to_vec();
    let result_ty = if matches!(case, Case::Compare) {
        Ty::Bool
    } else {
        Ty::Word
    };
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(id),
        "large-spilled-operands",
        params,
        vec![result_ty],
    );
    let fillers: Vec<_> = (0..520).map(|_| fixnum_word(&mut builder, 1)).collect();
    let arg = |builder: &mut FunctionBuilder, index| {
        builder
            .push_op(OpKind::LoadArg { index }, &[Ty::Word])
            .expect("argument")[0]
    };
    let left = arg(&mut builder, 0);
    let right = arg(&mut builder, 1);
    let left = match case {
        Case::FixnumAdd => convert(&mut builder, Convert::WordToI64, left, Ty::I64),
        Case::StoreField | Case::Compare | Case::NamedCall => left,
    };
    let right = if matches!(case, Case::FixnumAdd) {
        convert(&mut builder, Convert::WordToI64, right, Ty::I64)
    } else {
        right
    };
    let argc = fixnum_word(&mut builder, 0);
    builder.push_op(OpKind::Safepoint, &[]).expect("safepoint");
    let result = emit_case(&mut builder, case, left, right, argc);
    for value in fillers {
        builder
            .push_op(
                OpKind::SetMultipleValues {
                    values: vec![value],
                },
                &[],
            )
            .expect("keep filler live");
    }
    builder
        .terminate(Terminator::Return {
            values: vec![result],
        })
        .expect("return");
    let function = builder.finish();
    let allocation = ncl_codegen::allocate(&function, ncl_codegen::AllocationTarget::AArch64);
    for value in [left, right] {
        assert!(
            matches!(
                allocation.location(value),
                Some(ncl_codegen::Location::Spill(slot)) if slot >= 511
            ),
            "{case:?} operand {value:?}: {:?}",
            allocation.location(value)
        );
    }
    function
}

#[test]
fn large_spilled_operands_execute_without_clobbering() {
    let mut stub = Assembler::new();
    stub.emit(&Inst::Mov {
        rd: RegOrSp::Reg(Reg(0)),
        rn: RegOrSp::Reg(Reg(16)),
    })
    .expect("symbol result");
    stub.emit(&Inst::Ret { rn: Reg(30) }).expect("stub return");
    let bytes = stub.finish().expect("stub encoding").bytes;
    let mut stub_code = alloc_code(bytes.len()).expect("stub allocation");
    write_code(&mut stub_code, 0, &bytes).expect("stub write");
    publish_code(&mut stub_code).expect("stub publication");
    let abi = NamedAbi(stub_code.address() as u64);

    for (id, case) in [
        Case::StoreField,
        Case::Compare,
        Case::FixnumAdd,
        Case::NamedCall,
    ]
    .into_iter()
    .enumerate()
    {
        let function = build(case, 201 + u32::try_from(id).expect("case index"));
        let compiled = compile_function_aarch64(&function, &abi).expect("lowering");
        assert!(compiled.frame_size > 4096, "{case:?}");
        let mut code = alloc_code(compiled.code.len()).expect("code allocation");
        write_code(&mut code, 0, &compiled.code).expect("code write");
        publish_code(&mut code).expect("code publication");
        let mut storage = [0_u64; 2];
        let (left, right, expected) = match case {
            Case::StoreField => (
                storage.as_mut_ptr() as u64,
                Word::fixnum(7).bits(),
                Word::fixnum(7).bits(),
            ),
            Case::Compare => (9, 9, 1),
            Case::FixnumAdd => (
                Word::fixnum(11).bits(),
                Word::fixnum(31).bits(),
                Word::fixnum(42).bits(),
            ),
            Case::NamedCall => (
                Word::fixnum(23).bits(),
                Word::UNBOUND.bits(),
                Word::fixnum(23).bits(),
            ),
        };
        let mut thread = Thread::new();
        let (actual, _) = invoke_entry(
            &code,
            compiled.entry_offset as usize,
            &raw mut thread,
            2,
            [left, right, 0, 0],
            0,
        );
        assert_eq!(actual, expected, "{case:?}");
        if matches!(case, Case::StoreField) {
            assert_eq!(storage, [0, right], "store target");
        }
    }
}
