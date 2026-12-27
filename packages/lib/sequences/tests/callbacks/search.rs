use super::*;

#[test]
fn search_and_mismatch_preserve_allocating_key_results_across_gc() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, test, key) = callback_setup(&runtime, &mut ctx);
    let mut test = test;
    let test_root = ncl_object::push_root(&mut ctx, &mut test);
    let mut key = key;
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("missing LIST"));
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut equal = runtime
        .function(&mut ctx, "COMMON-LISP", "EQUAL")
        .unwrap_or_else(|| panic!("missing EQUAL"));
    let equal_root = ncl_object::push_root(&mut ctx, &mut equal);
    let mut pattern = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    let pattern_root = ncl_object::push_root(&mut ctx, &mut pattern);
    let mut sequence = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    let sequence_root = ncl_object::push_root(&mut ctx, &mut sequence);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "SEARCH",
            &[pattern, sequence, key, list, test, equal]
        ),
        Word::fixnum(0)
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "MISMATCH",
            &[pattern, sequence, key, list, test, equal]
        ),
        Word::fixnum(1)
    );
    assert!(ncl_object::pop_root(&mut ctx, sequence_root));
    assert!(ncl_object::pop_root(&mut ctx, pattern_root));
    assert!(ncl_object::pop_root(&mut ctx, equal_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
    assert!(ncl_object::pop_root(&mut ctx, test_root));
}
