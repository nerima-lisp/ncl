//! Writes that a stream rejects because of the value or its own state.

#![expect(clippy::unwrap_used, reason = "tests assert on rejected writes")]

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_simple_vector};
use ncl_streams::make_stream;

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    let function = FunctionObject::try_from(word).unwrap();
    runtime.call_builtin(ctx, function, args)
}

fn stream_over(runtime: &Runtime, ctx: &mut ThreadContext, state: &[Word]) -> Word {
    let state = make_simple_vector(ctx, runtime, state).unwrap();
    make_stream(
        ctx,
        runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        state,
        Word::NIL,
    )
    .unwrap()
    .into()
}

#[test]
fn write_byte_rejects_a_value_outside_one_octet() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime).unwrap();
    let stream = stream_over(&runtime, &mut ctx, &[Word::fixnum(0), Word::fixnum(0)]);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "WRITE-BYTE",
            &[Word::fixnum(256), stream]
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn write_char_rejects_a_stream_whose_position_is_not_a_fixnum() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime).unwrap();
    // State kind 0 is a data stream and -2 is a string output stream.
    for kind in [0, -2] {
        let stream = stream_over(
            &runtime,
            &mut ctx,
            &[Word::fixnum(kind), Word::NIL, Word::NIL],
        );
        assert_eq!(
            call(
                &runtime,
                &mut ctx,
                "WRITE-CHAR",
                &[Word::character(u32::from('a')), stream]
            ),
            Err(ObjectError::Layout)
        );
    }
}
