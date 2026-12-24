use super::*;

#[test]
fn executes_constant_return_in_published_code() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(0),
        "constant",
        Vec::new(),
        vec![Ty::Word],
    );
    let constant = fixnum_i64(&mut builder, 42);
    let value = i64_to_word(&mut builder, constant);
    builder
        .terminate(Terminator::Return {
            values: vec![value],
        })
        .expect("return terminator");
    let abi = X86_64Abi;
    let compiled = compile_function_x86_64(&builder.finish(), &abi).expect("lowering");
    let mut code = alloc_code(compiled.code.len()).expect("code allocation");
    write_code(&mut code, 0, &compiled.code).expect("code write");
    publish_code(&mut code).expect("code publication");
    let mut thread = Thread::new();
    let (value, count) = invoke_entry(
        &code,
        compiled.entry_offset as usize,
        &raw mut thread,
        0,
        [0; 4],
        0,
    );
    assert_eq!(value, Word::fixnum(42).bits());
    assert_eq!(count, 1);
}

#[test]
fn executes_immediate_constants_as_words() {
    fn run(constant: Constant, id: u32) -> Word {
        let mut builder = FunctionBuilder::new(
            ncl_ir::FunctionId(id),
            "immediate",
            Vec::new(),
            vec![Ty::Word],
        );
        let is_fixnum = matches!(&constant, Constant::Fixnum(_));
        let constant = builder.add_constant(constant);
        let result_ty = if is_fixnum { Ty::I64 } else { Ty::Word };
        let value = builder
            .push_op(OpKind::Const { result: constant }, &[result_ty])
            .expect("constant operation")[0];
        let value = if is_fixnum {
            i64_to_word(&mut builder, value)
        } else {
            value
        };
        builder
            .terminate(Terminator::Return {
                values: vec![value],
            })
            .expect("return terminator");
        let compiled = compile_function_x86_64(&builder.finish(), &X86_64Abi).expect("lowering");
        let mut code = alloc_code(compiled.code.len()).expect("code allocation");
        write_code(&mut code, 0, &compiled.code).expect("code write");
        publish_code(&mut code).expect("code publication");
        let mut thread = Thread::new();
        let (value, count) = invoke_entry(
            &code,
            compiled.entry_offset as usize,
            &raw mut thread,
            0,
            [0; 4],
            0,
        );
        assert_eq!(count, 1);
        Word::from_bits(value)
    }

    assert_eq!(run(Constant::Character(65), 1), Word::character(65));
    assert_eq!(run(Constant::T, 2), Word::TRUE);
    assert_eq!(run(Constant::Nil, 3), Word::NIL);
    assert_eq!(run(Constant::Unbound, 4), Word::UNBOUND);
    assert_eq!(run(Constant::Fixnum(17), 5), Word::fixnum(17));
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

    let compiled = compile_function_x86_64(&builder.finish(), &X86_64Abi).expect("lowering");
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
