#![expect(clippy::unwrap_used, reason = "tests assert stream resource bounds")]
//! Resource bounds of string output streams.

use ncl_object::{
    FunctionObject, Runtime, ThreadContext, Word, car, make_simple_vector, pop_root, push_root,
    simple_vector_ref, simple_vector_set, string_length, string_ref,
};
use ncl_streams::{Stream, stream_state};
use ncl_sys::{AllocationTrackingAllocator, AllocationTrackingScope};

#[global_allocator]
static ALLOCATOR: AllocationTrackingAllocator = AllocationTrackingAllocator;

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn function(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    FunctionObject::try_from(runtime.function(ctx, "COMMON-LISP", name).unwrap()).unwrap()
}

#[test]
fn small_outputs_have_bounded_buffer_capacity() {
    let (runtime, mut ctx) = setup();
    let make_output = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let write_char = function(&runtime, &mut ctx, "WRITE-CHAR");
    for length in [1_usize, 16, 128] {
        let mut stream = runtime.call_builtin(&mut ctx, make_output, &[]).unwrap();
        let root = push_root(&mut ctx, &mut stream);
        for _ in 0..length {
            runtime
                .call_builtin(
                    &mut ctx,
                    write_char,
                    &[Word::character(u32::from('x')), stream],
                )
                .unwrap();
        }
        let state = stream_state(&ctx, Stream::from_word(stream)).unwrap();
        let chunks = simple_vector_ref(&ctx, state, 2).unwrap();
        let chunk = car(&ctx, chunks).unwrap();
        let capacity = string_length(&ctx, chunk).unwrap();
        assert!(
            capacity <= 256,
            "{length} characters allocated {capacity} slots"
        );
        assert!(pop_root(&mut ctx, root));
    }
}

#[test]
fn fresh_line_after_newline_has_bounded_temporary_allocation() {
    ALLOCATOR.activate();
    let (runtime, mut ctx) = setup();
    let make_output = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let write_string = function(&runtime, &mut ctx, "WRITE-STRING");
    let fresh_line = function(&runtime, &mut ctx, "FRESH-LINE");
    for length in [8_064_usize, 16_256, 32_640] {
        let mut stream = runtime.call_builtin(&mut ctx, make_output, &[]).unwrap();
        let root = push_root(&mut ctx, &mut stream);
        let mut chars = vec!['x'; length];
        *chars.last_mut().unwrap() = '\n';
        let mut text = ncl_object::make_string(&mut ctx, &runtime, &chars).unwrap();
        let text_root = push_root(&mut ctx, &mut text);
        runtime
            .call_builtin(&mut ctx, write_string, &[text, stream])
            .unwrap();
        assert!(pop_root(&mut ctx, text_root));
        let scope = AllocationTrackingScope::start().unwrap();
        for _ in 0..16 {
            assert_eq!(
                runtime.call_builtin(&mut ctx, fresh_line, &[stream]),
                Ok(Word::NIL)
            );
        }
        let allocated = scope.allocated_bytes().unwrap();
        drop(scope);
        assert!(
            allocated < 262_144,
            "{length} characters caused {allocated} allocated bytes"
        );
        assert!(pop_root(&mut ctx, root));
    }
}

#[test]
fn many_short_output_streams_can_remain_live() {
    let (runtime, mut ctx) = setup();
    let make_output = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let write_char = function(&runtime, &mut ctx, "WRITE-CHAR");
    let get_output = function(&runtime, &mut ctx, "GET-OUTPUT-STREAM-STRING");
    let mut retained = make_simple_vector(&mut ctx, &runtime, &[Word::NIL; 200]).unwrap();
    let retained_root = push_root(&mut ctx, &mut retained);
    for index in 0..200 {
        let mut stream = runtime.call_builtin(&mut ctx, make_output, &[]).unwrap();
        let stream_root = push_root(&mut ctx, &mut stream);
        runtime
            .call_builtin(
                &mut ctx,
                write_char,
                &[Word::character(u32::from('x')), stream],
            )
            .unwrap();
        simple_vector_set(&mut ctx, retained, index, stream).unwrap();
        assert!(pop_root(&mut ctx, stream_root));
    }
    for index in 0..200 {
        let stream = simple_vector_ref(&ctx, retained, index).unwrap();
        let output = runtime
            .call_builtin(&mut ctx, get_output, &[stream])
            .unwrap();
        assert_eq!(string_length(&ctx, output), Ok(1));
        assert_eq!(string_ref(&ctx, output, 0), Ok('x'));
    }
    assert!(pop_root(&mut ctx, retained_root));
}

#[test]
fn output_and_column_cross_each_growth_boundary() {
    let (runtime, mut ctx) = setup();
    let make_output = function(&runtime, &mut ctx, "MAKE-STRING-OUTPUT-STREAM");
    let write_string = function(&runtime, &mut ctx, "WRITE-STRING");
    let get_output = function(&runtime, &mut ctx, "GET-OUTPUT-STREAM-STRING");
    let column = FunctionObject::try_from(
        runtime
            .function(&mut ctx, "NCL-EXT", "%STREAM-COLUMN")
            .unwrap(),
    )
    .unwrap();
    for length in [
        127_usize, 128, 129, 383, 384, 385, 65_407, 65_408, 65_409, 130_943, 130_944, 130_945,
    ] {
        let mut stream = runtime.call_builtin(&mut ctx, make_output, &[]).unwrap();
        let stream_root = push_root(&mut ctx, &mut stream);
        let mut chars = vec!['x'; length];
        *chars.get_mut(length / 2).unwrap() = '\n';
        let mut text = ncl_object::make_string(&mut ctx, &runtime, &chars).unwrap();
        let text_root = push_root(&mut ctx, &mut text);
        runtime
            .call_builtin(&mut ctx, write_string, &[text, stream])
            .unwrap();
        assert!(pop_root(&mut ctx, text_root));
        let expected_column = i64::try_from(length - length / 2 - 1).unwrap();
        assert_eq!(
            runtime.call_builtin(&mut ctx, column, &[stream]),
            Ok(Word::fixnum(expected_column))
        );
        let output = runtime
            .call_builtin(&mut ctx, get_output, &[stream])
            .unwrap();
        assert_eq!(string_length(&ctx, output), Ok(length));
        for (index, expected) in chars.into_iter().enumerate() {
            assert_eq!(string_ref(&ctx, output, index), Ok(expected));
        }
        assert_eq!(
            runtime.call_builtin(&mut ctx, column, &[stream]),
            Ok(Word::fixnum(0))
        );
        assert!(pop_root(&mut ctx, stream_root));
    }
}
