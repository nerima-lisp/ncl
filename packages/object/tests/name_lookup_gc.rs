//! Name lookups must not allocate: a moving collection inside one would leave
//! the `Word`s its caller holds by value stale.

use ncl_object::{Runtime, ThreadContext, Word, make_string, pop_root, push_root};

fn string(ctx: &mut ThreadContext, runtime: &Runtime, value: &str) -> Word {
    make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
        .unwrap_or_else(|error| panic!("string: {error:?}"))
}

/// Run `lookup` under GC stress and check that no young object moved.
fn assert_lookup_keeps_words_valid(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    lookup: impl FnOnce(&mut ThreadContext) -> Option<Word>,
) {
    // The test thread's Rust stack is scanned conservatively, which would pin
    // `held` and hide the move this test looks for.
    ctx.thread_access().set_conservative_scan_for_test(false);
    let held = string(ctx, runtime, "held by value");
    let mut tracked = held;
    let token = push_root(ctx, &mut tracked);
    ctx.set_gc_stress(true);
    let found = lookup(ctx);
    ctx.set_gc_stress(false);

    assert!(found.is_some(), "the registered name was not found");
    assert_eq!(tracked, held, "the lookup moved an object");
    assert!(pop_root(ctx, token));
}

#[test]
fn class_lookup_keeps_the_callers_words_valid() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let class = string(&mut ctx, &runtime, "class object");
    runtime
        .define_class(&mut ctx, "GC-LOOKUP-CLASS", class)
        .unwrap_or_else(|error| panic!("define class: {error:?}"));

    assert_lookup_keeps_words_valid(&mut ctx, &runtime, |ctx| {
        runtime.class(ctx, "GC-LOOKUP-CLASS")
    });
}

#[test]
fn function_lookup_keeps_the_callers_words_valid() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let function = string(&mut ctx, &runtime, "function object");
    runtime
        .define_function(&mut ctx, "COMMON-LISP", "GC-LOOKUP", function)
        .unwrap_or_else(|error| panic!("define function: {error:?}"));

    assert_lookup_keeps_words_valid(&mut ctx, &runtime, |ctx| {
        runtime.function(ctx, "COMMON-LISP", "GC-LOOKUP")
    });
}
