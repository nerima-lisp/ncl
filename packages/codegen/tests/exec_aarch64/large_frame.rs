use super::*;

#[test]
fn preserves_large_frame_spills_across_a_call() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(200),
        "large-frame-call",
        Vec::new(),
        vec![Ty::Word],
    );
    let values: Vec<_> = (0..520).map(|_| fixnum_word(&mut builder, 1)).collect();
    builder
        .push_op(
            OpKind::Builtin {
                name: "add".into(),
                args: vec![values[0], values[1]],
                specialization: None,
                specialization_disabled: false,
            },
            &[Ty::Word],
        )
        .expect("builtin call");
    for value in &values {
        builder
            .push_op(
                OpKind::SetMultipleValues {
                    values: vec![*value],
                },
                &[],
            )
            .expect("preserve live value");
    }
    builder
        .terminate(Terminator::Return {
            values: vec![values[0]],
        })
        .expect("return");
    let compiled = compile_function_aarch64(&builder.finish(), &BuiltinAbi).expect("lowering");
    assert!(compiled.frame_size > 4096);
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
    assert_eq!((value, count), (Word::fixnum(1).bits(), 1));
}

#[test]
fn reads_and_writes_spills_beyond_a_16_bit_byte_offset() {
    let mut builder = FunctionBuilder::new(
        ncl_ir::FunctionId(202),
        "huge-frame",
        Vec::new(),
        vec![Ty::Word; 20],
    );
    let values = (0_i64..)
        .take(8_300)
        .map(|value| fixnum_word(&mut builder, value))
        .collect::<Vec<_>>();
    for kept in values.chunks(20) {
        builder
            .push_op(
                OpKind::SetMultipleValues {
                    values: kept.to_vec(),
                },
                &[],
            )
            .expect("keep values live");
    }
    builder
        .terminate(Terminator::Return {
            values: [&values[..10], &values[values.len() - 10..]].concat(),
        })
        .expect("return");
    let function = builder.finish();
    let allocation = ncl_codegen::allocate(&function, ncl_codegen::AllocationTarget::AArch64);
    assert!(allocation.spill_words > 8_192);

    let compiled = compile_function_aarch64(&function, &BuiltinAbi).expect("lowering");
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
    let expected = (0..10).chain(8_290..8_300).map(Word::fixnum);
    assert_eq!(thread.multiple_values(), expected.collect::<Vec<_>>());
}
