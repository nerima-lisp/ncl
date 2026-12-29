//! Conditional forms retain their values as specified by CLHS 3.1.2.1.2.4.

use ncl_ir::{
    Constant, FunctionBuilder, FunctionId, OpKind, Param, ScalarTypeHint, Terminator, Ty, ValueId,
};
use ncl_opt::{FunctionPass, Module, Sccp};

#[test]
fn revisits_direct_uses_after_a_join_changes() {
    let mut b = FunctionBuilder::new(
        FunctionId(1),
        "revisit",
        vec![Param {
            name: "condition".into(),
            ty: Ty::Bool,
        }],
        vec![Ty::Word],
    );
    let entry = ncl_ir::BlockId(0);
    let t = b.add_constant(Constant::T);
    let nil = b.add_constant(Constant::Nil);
    let t_value = b
        .push_op(OpKind::Const { result: t }, &[Ty::Word])
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"))[0];
    let nil_value = b
        .push_op(OpKind::Const { result: nil }, &[Ty::Word])
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"))[0];
    let left = b.create_block(vec![]);
    let right = b.create_block(vec![]);
    let delay = b.create_block(vec![]);
    let joined = b.fresh_value();
    let join = b.create_block(vec![(Ty::Word, joined)]);
    let successor = b.create_block(vec![]);
    let value = b
        .push_op(
            OpKind::TypeHint {
                value: joined,
                ty: ScalarTypeHint::Boolean,
            },
            &[Ty::Word],
        )
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"))[0];
    b.terminate(Terminator::Return {
        values: vec![value],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.position_at(entry)
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.terminate(Terminator::Branch {
        condition: ValueId(0),
        then_target: left,
        then_args: vec![],
        else_target: right,
        else_args: vec![],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.position_at(left)
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.terminate(Terminator::Branch {
        condition: ValueId(0),
        then_target: join,
        then_args: vec![t_value],
        else_target: join,
        else_args: vec![t_value],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.position_at(right)
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.terminate(Terminator::Jump {
        target: delay,
        args: vec![],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.position_at(delay)
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.terminate(Terminator::Jump {
        target: join,
        args: vec![nil_value],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.position_at(join)
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    b.terminate(Terminator::Branch {
        condition: ValueId(0),
        then_target: successor,
        then_args: vec![],
        else_target: successor,
        else_args: vec![],
    })
    .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    let mut function = b.finish();
    Sccp.run(&mut function, &Module::default())
        .unwrap_or_else(|error| panic!("fixture failed: {error:?}"));
    assert!(matches!(
        function.blocks[successor.0 as usize].ops[0].kind,
        OpKind::TypeHint { .. }
    ));
}
