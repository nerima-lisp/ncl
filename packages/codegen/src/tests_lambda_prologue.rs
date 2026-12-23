#![expect(
    clippy::expect_used,
    reason = "The fixtures are valid IR, so an expect failure identifies broken test setup."
)]

use crate::tests_aarch64::Aarch64FixtureAbi;
use crate::tests_x86_64_fixture::X86_64FixtureAbi;
use crate::{CodegenError, compile_function_aarch64, compile_function_x86_64};
use ncl_ir::{Function, FunctionBuilder, OpKind, Param, Terminator, Ty, ValueId};

/// A generated lambda whose parameters overflow the argument registers and whose
/// body calls its first argument, with all of them unless in tail position.
fn calling_lambda(id: u32, tail_position: bool) -> Function {
    let params = ["argc", "a", "b", "c", "d", "e", "f", "g"]
        .into_iter()
        .map(|name| Param {
            name: name.into(),
            ty: Ty::Word,
        })
        .collect();
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(id),
        "generated-lambda-call",
        params,
        vec![Ty::Word],
    );
    let callee = ValueId(1);
    let args = [0, 2, 3, 4, 5, 6, 7].map(ValueId).to_vec();
    if tail_position {
        builder
            .terminate(Terminator::CallReturn {
                function: callee,
                args: args[..2].to_vec(),
            })
            .expect("call return");
    } else {
        let result = builder
            .push_op(
                OpKind::Call {
                    function: callee,
                    args,
                },
                &[Ty::Word],
            )
            .expect("call")[0];
        builder
            .terminate(Terminator::Return {
                values: vec![result],
            })
            .expect("return");
    }
    builder.finish()
}

#[test]
fn generated_lambda_calls_root_incoming_and_outgoing_arguments() {
    for function in [calling_lambda(120, false), calling_lambda(121, true)] {
        let aarch64 = compile_function_aarch64(&function, &Aarch64FixtureAbi::default())
            .expect("AArch64 lambda call compiles");
        let x86_64 = compile_function_x86_64(&function, &X86_64FixtureAbi)
            .expect("x86-64 lambda call compiles");
        assert_eq!(aarch64.safepoint_maps.len(), 1);
        assert_eq!(x86_64.safepoint_maps.len(), 1);
    }
}

#[test]
fn a_function_without_blocks_is_rejected() {
    let mut function = calling_lambda(122, false);
    function.blocks.clear();

    assert!(matches!(
        compile_function_aarch64(&function, &Aarch64FixtureAbi::default()),
        Err(CodegenError::EmptyFunction)
    ));
    assert!(matches!(
        compile_function_x86_64(&function, &X86_64FixtureAbi),
        Err(CodegenError::EmptyFunction)
    ));
}
