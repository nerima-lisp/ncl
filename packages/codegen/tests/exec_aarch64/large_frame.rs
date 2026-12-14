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
