//! GC-stress coverage for sequence callbacks and set operations.

use std::collections::HashMap;

use ncl_object::{FunctionObject, Package, Runtime, ThreadContext, Word};

#[path = "callbacks/predicates.rs"]
mod predicates;
#[path = "callbacks/reduce.rs"]
mod reduce;
#[path = "callbacks/search.rs"]
mod search;

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    name: &str,
    args: &[Word],
) -> Word {
    assert!(functions.contains_key(name), "missing builtin {name}");
    ncl_object::with_rooted_slice(ctx, args, |ctx, args| {
        let function = runtime
            .function(ctx, "COMMON-LISP", name)
            .unwrap_or_else(|| panic!("missing builtin {name}"));
        let function = FunctionObject::try_from(function)
            .unwrap_or_else(|_| panic!("{name} is not a function"));
        runtime.call_builtin(ctx, function, args)
    })
    .unwrap_or_else(|error| panic!("{name} failed: {error:?}"))
}

fn assert_list(ctx: &ThreadContext, list: Word, expected: &[Word]) {
    let mut cursor = list;
    for &value in expected {
        assert!(cursor.is_cons());
        assert_eq!(ncl_object::car(ctx, cursor), Ok(value));
        cursor = ncl_object::cdr(ctx, cursor).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    }
    assert_eq!(cursor, Word::NIL);
}

fn assert_map_without_result_type(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    function: Word,
    source: Word,
) {
    assert_eq!(
        call(
            runtime,
            ctx,
            functions,
            "MAP",
            &[Word::NIL, function, source]
        ),
        Word::NIL
    );
}

fn callback_setup(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
) -> (HashMap<String, FunctionObject>, Word, Word) {
    let names = [
        "LIST",
        "MAPCAR",
        "MAP",
        "MAP-INTO",
        "REDUCE",
        "SORT",
        "UNION",
        "EVERY",
        "INTERSECTION",
        "SUBSETP",
        "ADJOIN",
        "SEARCH",
        "MISMATCH",
        "FIND",
        "FIND-IF",
        "POSITION-IF-NOT",
        "COUNT-IF",
        "REMOVE-IF-NOT",
        "SUBSTITUTE-IF",
        "SUBSTITUTE",
        "CAR",
        "CONS",
    ];
    let functions = names
        .into_iter()
        .map(|name| {
            let word = runtime
                .function(ctx, "COMMON-LISP", name)
                .unwrap_or_else(|| panic!("missing {name}"));
            (
                name.to_owned(),
                FunctionObject::try_from(word)
                    .unwrap_or_else(|_| panic!("{name} is not a function")),
            )
        })
        .collect::<HashMap<_, _>>();
    let keyword_package = runtime
        .find_package(ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("missing KEYWORD package"));
    let (test_keyword, _) = Package::from_word(keyword_package)
        .intern(ctx, runtime, "TEST")
        .unwrap_or_else(|error| panic!("intern TEST: {error:?}"));
    let (key_keyword, _) = Package::from_word(keyword_package)
        .intern(ctx, runtime, "KEY")
        .unwrap_or_else(|error| panic!("intern KEY: {error:?}"));
    (functions, test_keyword, key_keyword)
}

#[test]
fn set_operations_cover_overlapping_and_missing_members() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, _, _) = callback_setup(&runtime, &mut ctx);
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut both = call(&runtime, &mut ctx, &functions, "LIST", &[one, two]);
    let both_root = ncl_object::push_root(&mut ctx, &mut both);
    let mut second = call(&runtime, &mut ctx, &functions, "LIST", &[two, one]);
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let mut missing = call(&runtime, &mut ctx, &functions, "LIST", &[one, three]);
    let missing_root = ncl_object::push_root(&mut ctx, &mut missing);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "INTERSECTION",
        &[both, second],
    );
    let first = ncl_object::car(&ctx, result).unwrap_or_else(|error| panic!("car: {error:?}"));
    let rest = ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    let last = ncl_object::car(&ctx, rest).unwrap_or_else(|error| panic!("car: {error:?}"));
    assert!((first == one && last == two) || (first == two && last == one));
    assert_eq!(ncl_object::cdr(&ctx, rest), Ok(Word::NIL));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "SUBSETP", &[missing, both]),
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "SUBSETP", &[both, second]),
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "ADJOIN", &[two, both]),
        both
    );

    assert!(ncl_object::pop_root(&mut ctx, missing_root));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, both_root));
}

#[test]
fn set_operations_reject_non_sequences_in_either_argument() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    for name in ["INTERSECTION", "SUBSETP"] {
        let mut word = runtime
            .function(&mut ctx, "COMMON-LISP", name)
            .unwrap_or_else(|| panic!("missing builtin {name}"));
        let root = ncl_object::push_root(&mut ctx, &mut word);
        for args in [[Word::fixnum(1), Word::NIL], [Word::NIL, Word::fixnum(1)]] {
            let function = FunctionObject::try_from(word)
                .unwrap_or_else(|_| panic!("{name} is not a function"));
            assert!(matches!(
                runtime.call_builtin(&mut ctx, function, &args),
                Err(ncl_object::ObjectError::TypeError)
            ));
        }
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
}

#[test]
fn reduce_empty_sequence_calls_function_without_arguments() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, _, _) = callback_setup(&runtime, &mut ctx);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("missing LIST"));
    let root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "REDUCE", &[list, Word::NIL]),
        Word::NIL
    );
    assert!(ncl_object::pop_root(&mut ctx, root));
}

#[test]
fn sequence_mapping_callbacks_survive_gc_stress() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, test_keyword, key_keyword) = callback_setup(&runtime, &mut ctx);
    let values = [Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)];
    let mut one = call(&runtime, &mut ctx, &functions, "LIST", &[values[0]]);
    let one_root = ncl_object::push_root(&mut ctx, &mut one);
    let mut two = call(&runtime, &mut ctx, &functions, "LIST", &[values[1]]);
    let two_root = ncl_object::push_root(&mut ctx, &mut two);
    let mut three = call(&runtime, &mut ctx, &functions, "LIST", &[values[2]]);
    let three_root = ncl_object::push_root(&mut ctx, &mut three);
    let mut source = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let source_root = ncl_object::push_root(&mut ctx, &mut source);
    let mut destination = call(&runtime, &mut ctx, &functions, "LIST", &values);
    let destination_root = ncl_object::push_root(&mut ctx, &mut destination);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("CAR should be registered"));
    let car_root = ncl_object::push_root(&mut ctx, &mut car);
    let mut cons = runtime
        .function(&mut ctx, "COMMON-LISP", "CONS")
        .unwrap_or_else(|| panic!("CONS should be registered"));
    let cons_root = ncl_object::push_root(&mut ctx, &mut cons);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("LIST should be registered"));
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut test_keyword = test_keyword;
    let test_keyword_root = ncl_object::push_root(&mut ctx, &mut test_keyword);
    let mut key_keyword = key_keyword;
    let key_keyword_root = ncl_object::push_root(&mut ctx, &mut key_keyword);
    let mapped = call(&runtime, &mut ctx, &functions, "MAPCAR", &[car, source]);
    assert_list(&ctx, mapped, &values);
    assert_map_without_result_type(&runtime, &mut ctx, &functions, car, source);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "MAP-INTO",
            &[destination, car, source],
        ),
        destination
    );
    assert_list(&ctx, destination, &values);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "MAP",
            &[Word::NIL, list, source],
        ),
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EVERY", &[list, source]),
        Word::TRUE
    );
    assert!(ncl_object::pop_root(&mut ctx, key_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, test_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, cons_root));
    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, destination_root));
    assert!(ncl_object::pop_root(&mut ctx, source_root));
    assert!(ncl_object::pop_root(&mut ctx, three_root));
    assert!(ncl_object::pop_root(&mut ctx, two_root));
    assert!(ncl_object::pop_root(&mut ctx, one_root));
}

#[test]
fn sequence_search_callbacks_survive_gc_stress() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, test_keyword, key_keyword) = callback_setup(&runtime, &mut ctx);
    let values = [Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)];
    let mut one = call(&runtime, &mut ctx, &functions, "LIST", &[values[0]]);
    let one_root = ncl_object::push_root(&mut ctx, &mut one);
    let mut two = call(&runtime, &mut ctx, &functions, "LIST", &[values[1]]);
    let two_root = ncl_object::push_root(&mut ctx, &mut two);
    let mut three = call(&runtime, &mut ctx, &functions, "LIST", &[values[2]]);
    let three_root = ncl_object::push_root(&mut ctx, &mut three);
    let mut source = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let source_root = ncl_object::push_root(&mut ctx, &mut source);
    let mut destination = call(&runtime, &mut ctx, &functions, "LIST", &values);
    let destination_root = ncl_object::push_root(&mut ctx, &mut destination);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("CAR should be registered"));
    let car_root = ncl_object::push_root(&mut ctx, &mut car);
    let mut cons = runtime
        .function(&mut ctx, "COMMON-LISP", "CONS")
        .unwrap_or_else(|| panic!("CONS should be registered"));
    let cons_root = ncl_object::push_root(&mut ctx, &mut cons);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("LIST should be registered"));
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut test_keyword = test_keyword;
    let test_keyword_root = ncl_object::push_root(&mut ctx, &mut test_keyword);
    let mut key_keyword = key_keyword;
    let key_keyword_root = ncl_object::push_root(&mut ctx, &mut key_keyword);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "FIND",
            &[one, source, key_keyword, list, test_keyword, cons],
        ),
        one
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "INTERSECTION",
            &[source, destination, key_keyword, list],
        ),
        Word::NIL
    );
    let reduced = call(&runtime, &mut ctx, &functions, "REDUCE", &[cons, source]);
    assert!(reduced.is_cons());
    assert!(ncl_object::pop_root(&mut ctx, key_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, test_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, cons_root));
    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, destination_root));
    assert!(ncl_object::pop_root(&mut ctx, source_root));
    assert!(ncl_object::pop_root(&mut ctx, three_root));
    assert!(ncl_object::pop_root(&mut ctx, two_root));
    assert!(ncl_object::pop_root(&mut ctx, one_root));
}

#[test]
fn sequence_set_callbacks_survive_gc_stress() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let (functions, test_keyword, key_keyword) = callback_setup(&runtime, &mut ctx);
    let values = [Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)];
    let mut one = call(&runtime, &mut ctx, &functions, "LIST", &[values[0]]);
    let one_root = ncl_object::push_root(&mut ctx, &mut one);
    let mut two = call(&runtime, &mut ctx, &functions, "LIST", &[values[1]]);
    let two_root = ncl_object::push_root(&mut ctx, &mut two);
    let mut three = call(&runtime, &mut ctx, &functions, "LIST", &[values[2]]);
    let three_root = ncl_object::push_root(&mut ctx, &mut three);
    let mut source = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let source_root = ncl_object::push_root(&mut ctx, &mut source);
    let mut destination = call(&runtime, &mut ctx, &functions, "LIST", &values);
    let destination_root = ncl_object::push_root(&mut ctx, &mut destination);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("CAR should be registered"));
    let car_root = ncl_object::push_root(&mut ctx, &mut car);
    let mut cons = runtime
        .function(&mut ctx, "COMMON-LISP", "CONS")
        .unwrap_or_else(|| panic!("CONS should be registered"));
    let cons_root = ncl_object::push_root(&mut ctx, &mut cons);
    let mut list = runtime
        .function(&mut ctx, "COMMON-LISP", "LIST")
        .unwrap_or_else(|| panic!("LIST should be registered"));
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut test_keyword = test_keyword;
    let test_keyword_root = ncl_object::push_root(&mut ctx, &mut test_keyword);
    let mut key_keyword = key_keyword;
    let key_keyword_root = ncl_object::push_root(&mut ctx, &mut key_keyword);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "SORT",
            &[source, cons, key_keyword, list],
        ),
        source
    );
    let union = call(
        &runtime,
        &mut ctx,
        &functions,
        "UNION",
        &[source, destination, test_keyword, cons],
    );
    // CONS matches every pair, so only the first list's three elements remain.
    let mut tail = union;
    for _ in 0..3 {
        assert!(tail.is_cons());
        tail = ncl_object::cdr(&ctx, tail).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    }
    assert_eq!(tail, Word::NIL);
    let substituted = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBSTITUTE",
        &[Word::fixnum(9), Word::fixnum(2), source, test_keyword, cons],
    );
    assert_list(&ctx, substituted, &[Word::fixnum(9); 3]);
    assert!(ncl_object::pop_root(&mut ctx, key_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, test_keyword_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, cons_root));
    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, destination_root));
    assert!(ncl_object::pop_root(&mut ctx, source_root));
    assert!(ncl_object::pop_root(&mut ctx, three_root));
    assert!(ncl_object::pop_root(&mut ctx, two_root));
    assert!(ncl_object::pop_root(&mut ctx, one_root));
}
