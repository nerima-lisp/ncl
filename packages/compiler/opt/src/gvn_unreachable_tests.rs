use super::{Fixture, GlobalValueNumbering, Module};
use crate::FunctionPass;
use ncl_ir::{BlockId, FunctionBuilder, FunctionId, OpKind, Param, Prim, Terminator, Ty, ValueId};

#[test]
fn unreachable_self_loop_uses_the_replacement_of_a_merged_value() {
    let mut builder = FunctionBuilder::new(
        FunctionId(1),
        "unreachable_use",
        vec![Param {
            name: "x".into(),
            ty: Ty::I64,
        }],
        vec![Ty::I64],
    );
    let add = |builder: &mut FunctionBuilder, value: ValueId| {
        builder
            .push_op(
                OpKind::Prim {
                    op: Prim::FixnumAdd,
                    args: vec![value, value],
                    condition: None,
                },
                &[Ty::I64],
            )
            .fixture()[0]
    };
    let first = add(&mut builder, ValueId(0));
    let second = add(&mut builder, ValueId(0));
    let spin = builder.create_block(Vec::new());
    add(&mut builder, second);
    builder.push_op(OpKind::Safepoint, &[]).fixture();
    builder
        .terminate(Terminator::Jump {
            target: spin,
            args: Vec::new(),
        })
        .fixture();
    let end = builder.create_block(Vec::new());
    builder
        .terminate(Terminator::Return {
            values: vec![second],
        })
        .fixture();
    builder.position_at(BlockId(0)).fixture();
    builder
        .terminate(Terminator::Jump {
            target: end,
            args: Vec::new(),
        })
        .fixture();
    let mut function = builder.finish();
    assert!(ncl_ir::verify(&function).is_ok());

    let changed = GlobalValueNumbering.run(&mut function, &Module::default());

    assert!(matches!(changed, Ok(true)), "{changed:?}");
    assert!(matches!(
        &function.blocks[1].ops[0].kind,
        OpKind::Prim { args, .. } if args == &[first, first]
    ));
}
