use super::*;

#[test]
fn reduce_roots_options_and_accumulator_across_gc() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, _, _) = callback_setup(&runtime, &mut ctx);
    let mut package = runtime
        .find_package(&ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("missing KEYWORD"));
    let package_root = ncl_object::push_root(&mut ctx, &mut package);
    let mut key = Package::from_word(package)
        .intern(&mut ctx, &runtime, "KEY")
        .unwrap_or_else(|e| panic!("KEY: {e:?}"))
        .0;
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut from_end = Package::from_word(package)
        .intern(&mut ctx, &runtime, "FROM-END")
        .unwrap_or_else(|e| panic!("FROM-END: {e:?}"))
        .0;
    let from_end_root = ncl_object::push_root(&mut ctx, &mut from_end);
    let mut initial = Package::from_word(package)
        .intern(&mut ctx, &runtime, "INITIAL-VALUE")
        .unwrap_or_else(|e| panic!("INITIAL-VALUE: {e:?}"))
        .0;
    let initial_root = ncl_object::push_root(&mut ctx, &mut initial);
    let mut start = Package::from_word(package)
        .intern(&mut ctx, &runtime, "START")
        .unwrap_or_else(|e| panic!("START: {e:?}"))
        .0;
    let start_root = ncl_object::push_root(&mut ctx, &mut start);
    let mut end = Package::from_word(package)
        .intern(&mut ctx, &runtime, "END")
        .unwrap_or_else(|e| panic!("END: {e:?}"))
        .0;
    let end_root = ncl_object::push_root(&mut ctx, &mut end);
    let mut cons = runtime
        .function(&mut ctx, "COMMON-LISP", "CONS")
        .unwrap_or_else(|| panic!("CONS"));
    let cons_root = ncl_object::push_root(&mut ctx, &mut cons);
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("CAR"));
    let car_root = ncl_object::push_root(&mut ctx, &mut car);
    let mut one = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    let one_root = ncl_object::push_root(&mut ctx, &mut one);
    let mut two = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(2)]);
    let two_root = ncl_object::push_root(&mut ctx, &mut two);
    let mut three = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(3)]);
    let three_root = ncl_object::push_root(&mut ctx, &mut three);
    let mut source = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let source_root = ncl_object::push_root(&mut ctx, &mut source);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "REDUCE",
        &[
            cons,
            source,
            key,
            car,
            from_end,
            Word::TRUE,
            initial,
            Word::NIL,
            start,
            Word::fixnum(1),
            end,
            Word::fixnum(3),
        ],
    );
    assert_list(&ctx, result, &[Word::fixnum(2), Word::fixnum(3)]);
    assert!(ncl_object::pop_root(&mut ctx, source_root));
    assert!(ncl_object::pop_root(&mut ctx, three_root));
    assert!(ncl_object::pop_root(&mut ctx, two_root));
    assert!(ncl_object::pop_root(&mut ctx, one_root));
    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, cons_root));
    assert!(ncl_object::pop_root(&mut ctx, end_root));
    assert!(ncl_object::pop_root(&mut ctx, start_root));
    assert!(ncl_object::pop_root(&mut ctx, initial_root));
    assert!(ncl_object::pop_root(&mut ctx, from_end_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
    assert!(ncl_object::pop_root(&mut ctx, package_root));
}
