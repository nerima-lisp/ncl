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

#[test]
fn class_updates_invalidate_after_success_and_failure() {
    let (runtime, mut ctx) = setup();
    let generation = ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL).unwrap();
    let generation = ncl_object::HeapRootedWord::new(&ctx, generation).unwrap();
    let cell = ncl_object::make_cons(&mut ctx, &runtime, generation.get(), Word::NIL).unwrap();
    runtime.register_library_word("%CLOS-CLASS-GENERATION", cell);
    let cell = ncl_object::HeapRootedWord::new(&ctx, cell).unwrap();
    let before = ncl_object::car(&ctx, cell.get()).unwrap();
    let before = ncl_object::HeapRootedWord::new(&ctx, before).unwrap();
    runtime
        .define_class(&mut ctx, "TEST-CLASS", Word::TRUE)
        .unwrap();
    let after = ncl_object::car(&ctx, cell.get()).unwrap();
    assert_ne!(before.get(), after);
    let after = ncl_object::HeapRootedWord::new(&ctx, after).unwrap();
    let failed = runtime.with_class_generation_change(&mut ctx, |_| -> Result<(), _> {
        Err(ncl_object::ObjectError::TypeError)
    });
    assert_eq!(failed, Err(ncl_object::ObjectError::TypeError));
    assert_ne!(after.get(), ncl_object::car(&ctx, cell.get()).unwrap());
}

#[test]
fn failed_generation_allocation_does_not_change_the_class_table() {
    let (runtime, mut ctx) = setup();
    let generation = ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL).unwrap();
    let generation = ncl_object::HeapRootedWord::new(&ctx, generation).unwrap();
    let cell = ncl_object::make_cons(&mut ctx, &runtime, generation.get(), Word::NIL).unwrap();
    runtime.register_library_word("%CLOS-CLASS-GENERATION", cell);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .unwrap();
    let result = runtime.define_class(&mut ctx, "TEST-CLASS", Word::TRUE);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    assert!(result.is_err());
    assert_eq!(runtime.class(&mut ctx, "TEST-CLASS"), None);
}
