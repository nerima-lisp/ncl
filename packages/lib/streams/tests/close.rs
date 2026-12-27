//! Tests for stream closure and the resulting stream state.

use ncl_object::{
    FunctionObject, Package, Runtime, ThreadContext, Word, make_simple_vector, make_string,
    pop_root, push_root, simple_vector_ref,
};
use ncl_streams::{Stream, make_stream, stream_state};

fn builtin(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    let word = runtime
        .function(ctx, "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("missing builtin {name}"));
    FunctionObject::try_from(word)
        .unwrap_or_else(|error| panic!("invalid builtin {name}: {error:?}"))
}

#[test]
fn close_marks_stream_closed_under_gc_stress_and_strict_forwarding() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    ncl_lib_streams::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("streams: {error:?}"));
    let close = builtin(&runtime, &mut ctx, "CLOSE");
    let read_char = builtin(&runtime, &mut ctx, "READ-CHAR");
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    let state = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(0), Word::fixnum(0), Word::fixnum(65)],
    )
    .unwrap_or_else(|error| panic!("state: {error:?}"));
    let mut stream = make_stream(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        state,
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("stream: {error:?}"))
    .into();
    let stream_token = push_root(&mut ctx, &mut stream);

    assert_eq!(
        runtime.call_builtin(&mut ctx, close, &[stream]),
        Ok(Word::TRUE)
    );
    let closed_state = stream_state(&ctx, Stream::from_word(stream))
        .unwrap_or_else(|error| panic!("closed state: {error:?}"));
    assert_eq!(
        simple_vector_ref(&ctx, closed_state, 0),
        Ok(Word::fixnum(-3))
    );

    assert_eq!(
        runtime.call_builtin(&mut ctx, read_char, &[stream]),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, close, &[stream]),
        Ok(Word::TRUE)
    );
    assert!(pop_root(&mut ctx, stream_token));
}

#[test]
fn binary_and_state_predicates_run_under_gc_stress_and_strict_forwarding() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    ncl_lib_streams::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("streams: {error:?}"));
    let read_byte = builtin(&runtime, &mut ctx, "READ-BYTE");
    let open_stream_p = builtin(&runtime, &mut ctx, "OPEN-STREAM-P");
    let interactive_stream_p = builtin(&runtime, &mut ctx, "INTERACTIVE-STREAM-P");
    let state = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(0), Word::fixnum(0), Word::fixnum(65)],
    )
    .unwrap_or_else(|error| panic!("state: {error:?}"));
    let mut stream = make_stream(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        state,
        Word::NIL,
    )
    .unwrap_or_else(|error| panic!("stream: {error:?}"))
    .into();
    let stream_token = push_root(&mut ctx, &mut stream);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    assert_eq!(
        runtime.call_builtin(&mut ctx, open_stream_p, &[stream]),
        Ok(Word::TRUE)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, interactive_stream_p, &[stream]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, read_byte, &[stream]),
        Ok(Word::fixnum(65))
    );
    assert!(pop_root(&mut ctx, stream_token));
}

#[test]
fn open_output_stream_retains_sink_under_gc_stress_and_strict_forwarding() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    ncl_lib_streams::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("streams: {error:?}"));
    let open = builtin(&runtime, &mut ctx, "OPEN");
    let write_char = builtin(&runtime, &mut ctx, "WRITE-CHAR");
    let write_byte = builtin(&runtime, &mut ctx, "WRITE-BYTE");
    let finish_output = builtin(&runtime, &mut ctx, "FINISH-OUTPUT");
    let close = builtin(&runtime, &mut ctx, "CLOSE");
    let keyword = runtime
        .ensure_package(&mut ctx, "KEYWORD")
        .unwrap_or_else(|error| panic!("keyword: {error:?}"));
    let (direction, _) = Package::from_word(keyword)
        .intern(&mut ctx, &runtime, "DIRECTION")
        .unwrap_or_else(|error| panic!("direction: {error:?}"));
    let (output, _) = Package::from_word(keyword)
        .intern(&mut ctx, &runtime, "OUTPUT")
        .unwrap_or_else(|error| panic!("output: {error:?}"));
    let path = format!("/tmp/ncl-stream-output-{}", std::process::id());
    let path_word = make_string(&mut ctx, &runtime, &path.chars().collect::<Vec<_>>())
        .unwrap_or_else(|error| panic!("path: {error:?}"));
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let stream = runtime
        .call_builtin(&mut ctx, open, &[path_word, direction, output])
        .unwrap_or_else(|error| panic!("open: {error:?}"));
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            write_char,
            &[Word::character(u32::from('z')), stream]
        ),
        Ok(Word::character(u32::from('z')))
    );
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            write_byte,
            &[Word::fixnum(i64::from(b'!')), stream]
        ),
        Ok(Word::fixnum(i64::from(b'!')))
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, finish_output, &[stream]),
        Ok(Word::NIL)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, close, &[stream]),
        Ok(Word::TRUE)
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read output: {error:?}")),
        "z!"
    );
    std::fs::remove_file(path).unwrap_or_else(|error| panic!("remove output: {error:?}"));
}
