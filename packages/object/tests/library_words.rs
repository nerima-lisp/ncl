//! Tests that words a library registers stay rooted while objects move.

#![expect(
    clippy::unwrap_used,
    reason = "tests assert on a runtime they have just created"
)]

use ncl_object::{
    ObjectRef, Runtime, ThreadContext, Word, classify_object, make_string, string_length,
    string_ref,
};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ctx.set_strict_forwarding(true);
    // The test thread's Rust stack is scanned conservatively, which would pin
    // the registered objects and hide whether the table's roots follow them.
    ctx.thread_access().set_conservative_scan_for_test(false);
    (runtime, ctx)
}

fn text(ctx: &ThreadContext, word: Word) -> String {
    assert!(matches!(classify_object(ctx, word), ObjectRef::String(_)));
    (0..string_length(ctx, word).unwrap())
        .map(|index| string_ref(ctx, word, index).unwrap())
        .collect()
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, value: &str) -> Word {
    make_string(ctx, runtime, &value.chars().collect::<Vec<_>>()).unwrap()
}

#[test]
fn a_registered_word_follows_its_object_when_it_moves() {
    let (runtime, mut ctx) = setup();
    assert_eq!(runtime.library_word("FIRST"), None);
    let allocated = string(&mut ctx, &runtime, "kept only by the table");
    runtime.register_library_word("FIRST", allocated);

    ctx.collect(true).unwrap();

    let moved = runtime.library_word("FIRST").unwrap();
    assert_ne!(moved, allocated, "the collection did not move the object");
    assert_eq!(text(&ctx, moved), "kept only by the table");
}

#[test]
fn registering_a_name_again_replaces_its_word() {
    let (runtime, mut ctx) = setup();
    let first = string(&mut ctx, &runtime, "first");
    runtime.register_library_word("NAME", first);
    let second = string(&mut ctx, &runtime, "second");
    runtime.register_library_word("NAME", second);

    ctx.collect(true).unwrap();
    ctx.collect(true).unwrap();

    let word = runtime.library_word("NAME").unwrap();
    assert_eq!(text(&ctx, word), "second");
}
