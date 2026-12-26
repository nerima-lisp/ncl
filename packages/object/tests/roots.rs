//! Integration tests for rooted word stacks and heap-root registration.

use ncl_object::{
    HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, car, make_cons, pop_root,
    push_heap_root, push_root, try_pop_root, try_push_root, unregister_heap_root, with_roots,
};

fn setup() -> (Runtime, Box<ThreadContext>) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = Box::new(ThreadContext::new());
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register failed: {error:?}"));
    ctx.set_strict_forwarding(true);
    (runtime, ctx)
}

#[test]
fn pop_root_rejects_non_lifo_token_without_corrupting_stack() {
    let (_runtime, mut ctx) = setup();
    let mut first = Word::fixnum(1);
    let mut second = Word::fixnum(2);
    let first_token = push_root(&mut ctx, &mut first);
    let second_token = push_root(&mut ctx, &mut second);

    assert!(!pop_root(&mut ctx, first_token));
    assert!(pop_root(&mut ctx, second_token));
    assert!(pop_root(&mut ctx, first_token));
}

#[test]
fn try_root_operations_round_trip_a_registered_context() {
    let (_runtime, mut ctx) = setup();
    let mut value = Word::NIL;
    let token = try_push_root(&mut ctx, &mut value)
        .unwrap_or_else(|error| panic!("push failed: {error:?}"));

    assert_eq!(try_pop_root(&mut ctx, token), Ok(true));
}

#[test]
fn dropping_registered_context_removes_heap_thread() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("Runtime::new failed: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register failed: {error:?}"));
    drop(ctx);
    let mut replacement = ThreadContext::new();
    replacement
        .register(&runtime)
        .unwrap_or_else(|error| panic!("replacement register failed: {error:?}"));
    replacement
        .collect(true)
        .unwrap_or_else(|error| panic!("collect failed: {error:?}"));
}

#[test]
fn try_pop_root_allows_a_context_moved_after_registration() {
    let (_runtime, mut ctx) = setup();
    let mut value = Word::NIL;
    let token = push_root(&mut ctx, &mut value);
    let mut moved = Box::new(*ctx);

    assert_eq!(try_pop_root(&mut moved, token), Ok(true));
}

#[test]
fn unregister_heap_root_reports_invalid_tokens() {
    let (runtime, _ctx) = setup();
    let mut value = Word::TRUE;
    let token = push_heap_root(&runtime, &mut value);

    assert_eq!(unregister_heap_root(&runtime, token), Ok(()));
    assert_eq!(
        unregister_heap_root(&runtime, token),
        Err(ObjectError::RootStackCorrupted)
    );
}

#[test]
fn with_roots_follows_every_word_through_a_collection() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup();
    let mut conses = Vec::new();
    for count in 0..=20 {
        let words: Vec<_> = conses.iter().map(HeapRootedWord::get).collect();
        with_roots(&mut ctx, &words, |ctx, roots| {
            ctx.collect(true)?;
            assert_eq!(roots.len(), words.len());
            for (index, root) in (0_i64..).zip(roots) {
                assert_eq!(car(ctx, root.get()), Ok(Word::fixnum(index)));
            }
            Ok(())
        })?;
        let cons = make_cons(&mut ctx, &runtime, Word::fixnum(count), Word::NIL)?;
        conses.push(HeapRootedWord::new(&ctx, cons)?);
    }
    Ok(())
}

#[test]
fn with_roots_of_no_words_leaves_the_root_stack_alone() -> Result<(), ObjectError> {
    let (_runtime, mut ctx) = setup();
    let mut extra = Word::NIL;
    let extra_token = with_roots(&mut ctx, &[], |ctx, roots| {
        assert!(roots.is_empty());
        Ok(push_root(ctx, &mut extra))
    })?;
    assert!(pop_root(&mut ctx, extra_token));
    Ok(())
}
