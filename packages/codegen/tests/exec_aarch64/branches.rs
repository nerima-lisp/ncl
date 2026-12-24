use super::*;

#[test]
fn executes_both_branch_paths_with_block_arguments() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(2),
        "branch",
        vec![Param {
            name: "value".into(),
            ty: Ty::Word,
        }],
        vec![Ty::Word],
    );
    let argument = builder
        .push_op(OpKind::LoadArg { index: 0 }, &[Ty::Word])
        .expect("argument")[0];
    let expected = fixnum_word(&mut builder, 1);
    let condition = builder
        .push_op(
            OpKind::Compare {
                op: Compare::Eq,
                left: argument,
                right: expected,
            },
            &[Ty::Bool],
        )
        .expect("comparison")[0];
    let then_payload = fixnum_word(&mut builder, 101);
    let then_value = builder.fresh_value();
    let else_value = builder.fresh_value();
    let then_target = builder.create_block(vec![(Ty::Word, then_value)]);
    let else_target = builder.create_block(vec![(Ty::Word, else_value)]);
    builder
        .position_at(ncl_ir::BlockId(0))
        .expect("entry block");
    builder
        .terminate(Terminator::Branch {
            condition,
            then_target,
            then_args: vec![then_payload],
            else_target,
            else_args: vec![argument],
        })
        .expect("branch");
    builder.position_at(then_target).expect("then block");
    builder
        .terminate(Terminator::Return {
            values: vec![then_value],
        })
        .expect("then return");
    builder.position_at(else_target).expect("else block");
    builder
        .terminate(Terminator::Return {
            values: vec![else_value],
        })
        .expect("else return");

    let abi = Aarch64Abi;
    let compiled = compile_function_aarch64(&builder.finish(), &abi).expect("lowering");
    let mut code = alloc_code(compiled.code.len()).expect("code allocation");
    write_code(&mut code, 0, &compiled.code).expect("code write");
    publish_code(&mut code).expect("code publication");
    let mut thread = Thread::new();
    let mut invoke = |value| {
        invoke_entry(
            &code,
            compiled.entry_offset as usize,
            &raw mut thread,
            1,
            [Word::fixnum(value).bits(), 0, 0, 0],
            0,
        )
    };
    assert_eq!(invoke(1), (Word::fixnum(101).bits(), 1));
    assert_eq!(invoke(2), (Word::fixnum(2).bits(), 1));
}

const ROTATED: usize = 40;

/// Passes `ROTATED` params around a loop once, each to its neighbour, and
/// returns the 20 that start at `first`.
fn rotate_block_params(id: u32, first: usize) -> Vec<Word> {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(id),
        "rotate-block-params",
        Vec::new(),
        vec![Ty::Word; 20],
    );
    let initial = (0_i64..)
        .take(ROTATED)
        .map(|value| fixnum_word(&mut builder, value))
        .collect::<Vec<_>>();
    let rotated_once = fixnum_word(&mut builder, 1);
    let params = (0..ROTATED)
        .map(|_| builder.fresh_value())
        .collect::<Vec<_>>();
    let header = builder.create_block(params.iter().map(|&param| (Ty::Word, param)).collect());
    let rotate = builder.create_block(Vec::new());
    let exit = builder.create_block(Vec::new());
    builder
        .position_at(ncl_ir::BlockId(0))
        .expect("entry block");
    builder
        .terminate(Terminator::Jump {
            target: header,
            args: initial,
        })
        .expect("enter loop");
    builder.position_at(header).expect("loop header");
    let condition = builder
        .push_op(
            OpKind::Compare {
                op: Compare::Eq,
                left: params[0],
                right: rotated_once,
            },
            &[Ty::Bool],
        )
        .expect("comparison")[0];
    builder
        .terminate(Terminator::Branch {
            condition,
            then_target: exit,
            then_args: Vec::new(),
            else_target: rotate,
            else_args: Vec::new(),
        })
        .expect("loop branch");
    builder.position_at(rotate).expect("loop body");
    let mut args = params.clone();
    args.rotate_left(1);
    builder
        .terminate(Terminator::Jump {
            target: header,
            args,
        })
        .expect("rotate params");
    builder.position_at(exit).expect("loop exit");
    builder
        .terminate(Terminator::Return {
            values: params.iter().skip(first).take(20).copied().collect(),
        })
        .expect("return");

    let compiled = compile_function_aarch64(&builder.finish(), &Aarch64Abi).expect("lowering");
    let mut code = alloc_code(compiled.code.len()).expect("code allocation");
    write_code(&mut code, 0, &compiled.code).expect("code write");
    publish_code(&mut code).expect("code publication");
    let mut thread = Thread::new();
    let (_, count) = invoke_entry(
        &code,
        compiled.entry_offset as usize,
        &raw mut thread,
        0,
        [0; 4],
        0,
    );
    assert_eq!(count, 20);
    thread.multiple_values().to_vec()
}

#[test]
fn a_jump_moves_more_overlapping_arguments_than_a_short_offset_reaches() {
    let mut actual = rotate_block_params(300, 0);
    actual.extend(rotate_block_params(301, 20));
    let expected = (1_i64..40).chain([0]).map(Word::fixnum).collect::<Vec<_>>();
    assert_eq!(actual, expected);
}
