#![expect(clippy::unwrap_used, reason = "tests assert stream resource bounds")]
//! Resource bounds of string output streams.

use ncl_object::{
    FunctionObject, Runtime, ThreadContext, Word, car, pop_root, push_root, simple_vector_ref,
    string_length,
};
use ncl_streams::{Stream, stream_state};
use ncl_sys::{AllocationTrackingAllocator, AllocationTrackingScope};

#[global_allocator]
static ALLOCATOR: AllocationTrackingAllocator = AllocationTrackingAllocator;

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_streams::register(&runtime).unwrap();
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
                .call_builtin(&mut ctx, write_char, &[Word::character(u32::from('x')), stream])
                .unwrap();
        }
        let state = stream_state(&ctx, Stream::from_word(stream)).unwrap();
        let chunks = simple_vector_ref(&ctx, state, 2).unwrap();
        let chunk = car(&ctx, chunks).unwrap();
        let capacity = string_length(&ctx, chunk).unwrap();
        assert!(capacity <= 256, "{length} characters allocated {capacity} slots");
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
    for length in [4096_usize, 16_384, 32_768] {
        let mut stream = runtime.call_builtin(&mut ctx, make_output, &[]).unwrap();
        let root = push_root(&mut ctx, &mut stream);
        let mut chars = vec!['x'; length];
        *chars.last_mut().unwrap() = '\n';
        let text = ncl_object::make_string(&mut ctx, &runtime, &chars).unwrap();
        runtime.call_builtin(&mut ctx, write_string, &[text, stream]).unwrap();
        let scope = AllocationTrackingScope::start().unwrap();
        for _ in 0..16 {
            assert_eq!(runtime.call_builtin(&mut ctx, fresh_line, &[stream]), Ok(Word::NIL));
        }
        let allocated = scope.allocated_bytes().unwrap();
        drop(scope);
        assert!(allocated < 262_144, "{length} characters caused {allocated} allocated bytes");
        assert!(pop_root(&mut ctx, root));
    }
}
