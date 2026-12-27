use super::*;

#[test]
fn predicate_operations_use_allocating_keys_under_gc_stress() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, _, key) = callback_setup(&runtime, &mut ctx);
    let mut key = key;
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("missing LIST"));
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("missing CAR"));
    let car_root = ncl_object::push_root(&mut ctx, &mut car);
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let nine = Word::fixnum(9);
    let mut source = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[one, Word::NIL, two],
    );
    let source_root = ncl_object::push_root(&mut ctx, &mut source);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "FIND-IF",
            &[car, source, key, list]
        ),
        one
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "POSITION-IF-NOT",
            &[car, source, key, list]
        ),
        one
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "COUNT-IF",
            &[car, source, key, list]
        ),
        two
    );
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "REMOVE-IF-NOT",
        &[car, source, key, list],
    );
    assert_list(&ctx, result, &[one, two]);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBSTITUTE-IF",
        &[nine, car, source, key, list],
    );
    assert_list(&ctx, result, &[nine, Word::NIL, nine]);

    assert!(ncl_object::pop_root(&mut ctx, source_root));
    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
}
