//! Tests for registered list-operation builtins.

use std::collections::HashMap;

use ncl_object::{FunctionObject, ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word};

fn setup() -> (Runtime, ThreadContext, HashMap<String, FunctionObject>) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("context: {error:?}"));
    ncl_lib_sequences::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("sequences: {error:?}"));
    let functions = [
        "ACONS",
        "APPEND",
        "ASSOC",
        "CAR",
        "CONCATENATE",
        "CONS",
        "COPY-ALIST",
        "COPY-LIST",
        "ENDP",
        "EQUAL",
        "GETF",
        "GET-PROPERTIES",
        "LIST",
        "LIST-LENGTH",
        "LENGTH",
        "LISTP",
        "LAST",
        "LDIFF",
        "BUTLAST",
        "MISMATCH",
        "MEMBER",
        "NCONC",
        "NBUTLAST",
        "NTHCDR",
        "NREVERSE",
        "NRECONC",
        "PAIRLIS",
        "REMOVE",
        "RASSOC",
        "REST",
        "REVAPPEND",
        "SEARCH",
        "SUBSEQ",
        "TAILP",
        "SUBLIS",
        "NSUBLIS",
        "SUBST",
        "SUBST-IF",
        "SUBST-IF-NOT",
        "NSUBST",
        "NSUBST-IF",
        "NSUBST-IF-NOT",
    ]
    .into_iter()
    .map(|name| {
        let word = runtime
            .function(&mut ctx, "COMMON-LISP", name)
            .unwrap_or_else(|| panic!("missing builtin {name}"));
        (
            name.to_owned(),
            FunctionObject::try_from(word).unwrap_or_else(|_| panic!("{name} is not a function")),
        )
    })
    .collect();
    (runtime, ctx, functions)
}

#[test]
fn length_checks_list_spines() -> Result<(), ObjectError> {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LENGTH", &[Word::NIL]),
        Word::fixnum(0)
    );
    let list = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    );
    let root = ncl_object::HeapRootedWord::new(&ctx, list)?;
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LENGTH", &[root.get()]),
        Word::fixnum(3)
    );
    let tail = ncl_object::cdr(&ctx, root.get())?;
    let final_cons = ncl_object::cdr(&ctx, tail)?;
    ncl_object::rplacd(&mut ctx, final_cons, Word::fixnum(4))?;
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "LENGTH", &[root.get()]),
        Err(ObjectError::TypeError)
    );
    let tail = ncl_object::cdr(&ctx, root.get())?;
    let final_cons = ncl_object::cdr(&ctx, tail)?;
    ncl_object::rplacd(&mut ctx, final_cons, tail)?;
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "LENGTH", &[root.get()]),
        Err(ObjectError::TypeError)
    );
    let tail = ncl_object::cdr(&ctx, root.get())?;
    let final_cons = ncl_object::cdr(&ctx, tail)?;
    ncl_object::rplacd(&mut ctx, final_cons, final_cons)?;
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "LENGTH", &[root.get()]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "LENGTH", &[Word::fixnum(4)]),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

fn call_result(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    assert!(functions.contains_key(name), "missing builtin {name}");
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("missing builtin {name}"));
    let function =
        FunctionObject::try_from(function).unwrap_or_else(|_| panic!("{name} is not a function"));
    // Builtins can allocate, so keep their arguments rooted for the call.
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let rooted_args = roots.iter().map(|root| **root).collect::<Vec<_>>();
        runtime.call_builtin(ctx, function, &rooted_args)
    })
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    name: &str,
    args: &[Word],
) -> Word {
    call_result(runtime, ctx, functions, name, args)
        .unwrap_or_else(|error| panic!("{name} failed: {error:?}"))
}

#[test]
fn copy_list_copies_dotted_spine_and_shares_its_tail_during_gc() {
    let (runtime, mut ctx, functions) = setup();
    let mut tail = ncl_object::make_string(&mut ctx, &runtime, &['t'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    let mut second = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(2), tail],
    );
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), second],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(&runtime, &mut ctx, &functions, "COPY-LIST", &[list]);
    assert_ne!(result, list);
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(1)));
    let copied_second =
        ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_ne!(copied_second, second);
    assert_eq!(ncl_object::car(&ctx, copied_second), Ok(Word::fixnum(2)));
    assert_eq!(ncl_object::cdr(&ctx, copied_second), Ok(tail));
    assert_eq!(ncl_object::cdr(&ctx, list), Ok(second));
    assert_eq!(ncl_object::cdr(&ctx, second), Ok(tail));
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
}

#[test]
fn nbutlast_cuts_only_the_retained_prefix() {
    let (runtime, mut ctx, functions) = setup();
    for length in 1_usize..=4 {
        for count in 0..=length + 1 {
            let values: Vec<_> = (0..length)
                .map(|value| {
                    Word::fixnum(
                        i64::try_from(value).unwrap_or_else(|error| panic!("length: {error:?}")),
                    )
                })
                .collect();
            let mut list = Word::fixnum(42);
            let root = ncl_object::push_root(&mut ctx, &mut list);
            for &value in values.iter().rev() {
                list = call(&runtime, &mut ctx, &functions, "CONS", &[value, list]);
            }
            let result = call(
                &runtime,
                &mut ctx,
                &functions,
                "NBUTLAST",
                &[
                    list,
                    Word::fixnum(
                        i64::try_from(count).unwrap_or_else(|error| panic!("count: {error:?}")),
                    ),
                ],
            );
            if count == 0 || count >= length {
                assert_eq!(result, if count == 0 { list } else { Word::NIL });
                let mut cursor = list;
                for &value in &values {
                    assert_eq!(ncl_object::car(&ctx, cursor), Ok(value));
                    cursor = ncl_object::cdr(&ctx, cursor)
                        .unwrap_or_else(|error| panic!("cdr: {error:?}"));
                }
                assert_eq!(cursor, Word::fixnum(42));
            } else {
                assert_eq!(result, list);
                let expected = values
                    .iter()
                    .copied()
                    .take(length - count)
                    .collect::<Vec<_>>();
                assert_list(&ctx, list, &expected);
            }
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "NBUTLAST", &[Word::NIL]),
        Word::NIL
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "NBUTLAST",
            &[Word::fixnum(1)]
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "NBUTLAST",
            &[Word::NIL, Word::fixnum(-1)]
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn nbutlast_defaults_to_one_and_handles_large_counts() {
    let (runtime, mut ctx, functions) = setup();
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut second = ncl_object::cdr(&ctx, list).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let result = call(&runtime, &mut ctx, &functions, "NBUTLAST", &[list]);
    assert_eq!(result, list);
    assert_eq!(ncl_object::cdr(&ctx, list), Ok(second));
    assert_list(&ctx, result, &[Word::fixnum(1), Word::fixnum(2)]);
    let mut count: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let count_root = ncl_object::push_root(&mut ctx, &mut count);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "NBUTLAST", &[list, count]),
        Word::NIL
    );
    assert_list(&ctx, list, &[Word::fixnum(1), Word::fixnum(2)]);
    assert!(ncl_object::pop_root(&mut ctx, count_root));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn get_properties_finds_first_matching_indicator_and_rejects_invalid_lists() {
    let (runtime, mut ctx, functions) = setup();
    let mut plist = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[
            Word::fixnum(1),
            Word::fixnum(2),
            Word::fixnum(3),
            Word::fixnum(4),
        ],
    );
    let plist_root = ncl_object::push_root(&mut ctx, &mut plist);
    let mut indicators = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(3), Word::fixnum(1)],
    );
    let indicators_root = ncl_object::push_root(&mut ctx, &mut indicators);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "GET-PROPERTIES",
            &[plist, indicators]
        ),
        Word::fixnum(1)
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "GET-PROPERTIES",
            &[plist, Word::NIL]
        ),
        Word::NIL
    );
    let mut dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(9), Word::fixnum(10)],
    );
    let dotted_root = ncl_object::push_root(&mut ctx, &mut dotted);
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "GET-PROPERTIES",
            &[plist, dotted]
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "GET-PROPERTIES",
            &[dotted, indicators]
        ),
        Err(ObjectError::TypeError)
    );
    assert_list(
        &ctx,
        plist,
        &[
            Word::fixnum(1),
            Word::fixnum(2),
            Word::fixnum(3),
            Word::fixnum(4),
        ],
    );
    assert!(ncl_object::pop_root(&mut ctx, dotted_root));
    assert!(ncl_object::pop_root(&mut ctx, indicators_root));
    assert!(ncl_object::pop_root(&mut ctx, plist_root));
}

#[test]
fn pairlis_constructs_pairs_and_shares_the_existing_alist() {
    let (runtime, mut ctx, functions) = setup();
    let mut keys = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    let keys_root = ncl_object::push_root(&mut ctx, &mut keys);
    let mut data = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(3), Word::fixnum(4)],
    );
    let data_root = ncl_object::push_root(&mut ctx, &mut data);
    let existing_pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(9), Word::fixnum(10)],
    );
    let mut existing = call(&runtime, &mut ctx, &functions, "LIST", &[existing_pair]);
    let existing_root = ncl_object::push_root(&mut ctx, &mut existing);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "PAIRLIS",
        &[keys, data, existing],
    );
    let first = ncl_object::car(&ctx, result).unwrap_or_else(|error| panic!("car: {error:?}"));
    let rest = ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    let second = ncl_object::car(&ctx, rest).unwrap_or_else(|error| panic!("car: {error:?}"));
    let pairs = [
        (ncl_object::car(&ctx, first), ncl_object::cdr(&ctx, first)),
        (ncl_object::car(&ctx, second), ncl_object::cdr(&ctx, second)),
    ];
    assert!(
        pairs
            == [
                (Ok(Word::fixnum(1)), Ok(Word::fixnum(3))),
                (Ok(Word::fixnum(2)), Ok(Word::fixnum(4)))
            ]
            || pairs
                == [
                    (Ok(Word::fixnum(2)), Ok(Word::fixnum(4))),
                    (Ok(Word::fixnum(1)), Ok(Word::fixnum(3)))
                ]
    );
    assert_eq!(ncl_object::cdr(&ctx, rest), Ok(existing));
    assert_list(&ctx, keys, &[Word::fixnum(1), Word::fixnum(2)]);
    assert_list(&ctx, data, &[Word::fixnum(3), Word::fixnum(4)]);
    let existing_pair =
        ncl_object::car(&ctx, existing).unwrap_or_else(|error| panic!("car: {error:?}"));
    assert_eq!(ncl_object::car(&ctx, existing_pair), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, existing_pair), Ok(Word::fixnum(10)));
    assert_eq!(ncl_object::cdr(&ctx, existing), Ok(Word::NIL));
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, existing_root));
    assert!(ncl_object::pop_root(&mut ctx, data_root));
    assert!(ncl_object::pop_root(&mut ctx, keys_root));
}

#[test]
fn pairlis_handles_empty_inputs_and_rejects_bad_lists() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "PAIRLIS",
            &[Word::NIL, Word::NIL]
        ),
        Word::NIL
    );
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "PAIRLIS", &[dotted, dotted]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "PAIRLIS",
            &[Word::fixnum(1), Word::NIL]
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "PAIRLIS",
            &[Word::NIL, Word::NIL, Word::fixnum(7)]
        ),
        Err(ObjectError::TypeError)
    );
    let mut single = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    let single_root = ncl_object::push_root(&mut ctx, &mut single);
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "PAIRLIS",
            &[single, Word::NIL]
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "PAIRLIS",
            &[Word::NIL, single]
        ),
        Err(ObjectError::TypeError)
    );
    assert!(ncl_object::pop_root(&mut ctx, single_root));
}

#[test]
fn assoc_and_member_use_eql_for_distinct_equal_numbers() {
    let (runtime, mut ctx, functions) = setup();
    let mut stored: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let stored_root = ncl_object::push_root(&mut ctx, &mut stored);
    let mut pair = call(&runtime, &mut ctx, &functions, "CONS", &[stored, stored]);
    let pair_root = ncl_object::push_root(&mut ctx, &mut pair);
    let mut alist = call(&runtime, &mut ctx, &functions, "LIST", &[pair]);
    let alist_root = ncl_object::push_root(&mut ctx, &mut alist);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[stored]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut sought: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let sought_root = ncl_object::push_root(&mut ctx, &mut sought);
    assert_ne!(stored, sought);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "ASSOC", &[sought, alist]),
        pair
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "RASSOC", &[sought, alist]),
        pair
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "MEMBER", &[sought, list]),
        list
    );
    assert!(ncl_object::pop_root(&mut ctx, sought_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, alist_root));
    assert!(ncl_object::pop_root(&mut ctx, pair_root));
    assert!(ncl_object::pop_root(&mut ctx, stored_root));
}

#[test]
fn assoc_and_rassoc_skip_nil_entries() {
    let (runtime, mut ctx, functions) = setup();
    let mut pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::NIL, Word::fixnum(2)],
    );
    let pair_root = ncl_object::push_root(&mut ctx, &mut pair);
    let mut alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::NIL, pair, Word::NIL],
    );
    let alist_root = ncl_object::push_root(&mut ctx, &mut alist);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "ASSOC", &[Word::NIL, alist]),
        pair
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "RASSOC",
            &[Word::fixnum(2), alist]
        ),
        pair
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "ASSOC",
            &[Word::fixnum(3), alist]
        ),
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "RASSOC",
            &[Word::NIL, alist]
        ),
        Word::NIL
    );
    let invalid = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "ASSOC",
            &[Word::NIL, invalid]
        ),
        Err(ObjectError::TypeError)
    );
    assert!(ncl_object::pop_root(&mut ctx, alist_root));
    assert!(ncl_object::pop_root(&mut ctx, pair_root));
}

#[test]
fn ldiff_copies_prefixes_and_retains_unmatched_dotted_tail() {
    let (runtime, mut ctx, functions) = setup();
    let mut tail = ncl_object::make_string(&mut ctx, &runtime, &['t'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    let mut second = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(2), tail],
    );
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), second],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let prefix = call(&runtime, &mut ctx, &functions, "LDIFF", &[list, second]);
    assert_list(&ctx, prefix, &[Word::fixnum(1)]);
    assert_ne!(prefix, list);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LDIFF", &[list, list]),
        Word::NIL
    );
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "LDIFF",
        &[list, Word::fixnum(42)],
    );
    assert_ne!(result, list);
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(1)));
    let result_second =
        ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_ne!(result_second, second);
    assert_eq!(ncl_object::car(&ctx, result_second), Ok(Word::fixnum(2)));
    assert_eq!(ncl_object::cdr(&ctx, result_second), Ok(tail));
    assert_eq!(ncl_object::cdr(&ctx, list), Ok(second));
    assert_eq!(ncl_object::cdr(&ctx, second), Ok(tail));
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
}

#[test]
fn ldiff_matches_atomic_tail_and_rejects_atomic_list() {
    let (runtime, mut ctx, functions) = setup();
    let list = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(42)],
    );
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "LDIFF",
        &[list, Word::fixnum(42)],
    );
    assert_list(&ctx, result, &[Word::fixnum(1)]);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "LDIFF",
            &[Word::NIL, Word::fixnum(42)]
        ),
        Word::NIL
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "LDIFF",
            &[Word::fixnum(1), Word::fixnum(1)]
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn ldiff_matches_equal_bignum_tail() {
    let (runtime, mut ctx, functions) = setup();
    let mut tail: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), tail],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let equal_tail: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 70)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    assert_ne!(tail, equal_tail);
    let result = call(&runtime, &mut ctx, &functions, "LDIFF", &[list, equal_tail]);
    assert_list(&ctx, result, &[Word::fixnum(1)]);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
}

#[test]
fn copy_alist_copies_spine_and_pairs_without_copying_their_contents() {
    let (runtime, mut ctx, functions) = setup();
    let mut key = ncl_object::make_string(&mut ctx, &runtime, &['k'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[key, Word::fixnum(2)],
    );
    let pair_root = ncl_object::push_root(&mut ctx, &mut pair);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[pair, Word::NIL, Word::fixnum(7)],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(&runtime, &mut ctx, &functions, "COPY-ALIST", &[list]);
    assert_ne!(result, list);
    let copied_pair =
        ncl_object::car(&ctx, result).unwrap_or_else(|error| panic!("car: {error:?}"));
    assert_ne!(copied_pair, pair);
    assert_eq!(ncl_object::car(&ctx, copied_pair), Ok(key));
    assert_eq!(ncl_object::cdr(&ctx, copied_pair), Ok(Word::fixnum(2)));
    assert_eq!(ncl_object::car(&ctx, list), Ok(pair));
    let rest = ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_list(&ctx, rest, &[Word::NIL, Word::fixnum(7)]);
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, pair_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
}

#[test]
fn copy_alist_handles_nil_and_rejects_dotted_outer_lists() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "COPY-ALIST", &[Word::NIL]),
        Word::NIL
    );
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::NIL, Word::fixnum(1)],
    );
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "COPY-ALIST", &[dotted]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "COPY-ALIST",
            &[Word::fixnum(1)]
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn nthcdr_returns_the_reached_tail() {
    let (runtime, mut ctx, functions) = setup();
    for length in 1..=4 {
        for tail in [Word::NIL, Word::fixnum(42)] {
            let mut list = tail;
            let root = ncl_object::push_root(&mut ctx, &mut list);
            for value in 0..length {
                list = call(
                    &runtime,
                    &mut ctx,
                    &functions,
                    "CONS",
                    &[Word::fixnum(value), list],
                );
            }
            let mut expected = list;
            for index in 0..=length {
                assert_eq!(
                    call_result(
                        &runtime,
                        &mut ctx,
                        &functions,
                        "NTHCDR",
                        &[Word::fixnum(index), list]
                    ),
                    Ok(expected),
                    "length={length} index={index} tail={tail:?}"
                );
                if index < length {
                    expected = ncl_object::cdr(&ctx, expected)
                        .unwrap_or_else(|error| panic!("cdr: {error:?}"));
                }
            }
            let beyond = call_result(
                &runtime,
                &mut ctx,
                &functions,
                "NTHCDR",
                &[Word::fixnum(length + 1), list],
            );
            if tail == Word::NIL {
                assert_eq!(beyond, Ok(Word::NIL));
            } else {
                assert!(matches!(beyond, Err(ObjectError::TypeError)));
            }
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
}

#[test]
fn acons_allocates_a_pair_and_shares_its_tail_during_gc() {
    let (runtime, mut ctx, functions) = setup();
    let mut key = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::NIL],
    );
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut value = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(2), Word::NIL],
    );
    let value_root = ncl_object::push_root(&mut ctx, &mut value);
    let mut tail = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::NIL],
    );
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    for end_kind in 0..3 {
        let end = match end_kind {
            0 => Word::NIL,
            1 => Word::fixnum(42),
            _ => tail,
        };
        let result = call(&runtime, &mut ctx, &functions, "ACONS", &[key, value, end]);
        let pair = ncl_object::car(&ctx, result).unwrap_or_else(|error| panic!("car: {error:?}"));
        assert_eq!(ncl_object::car(&ctx, pair), Ok(key));
        assert_eq!(ncl_object::cdr(&ctx, pair), Ok(value));
        assert_eq!(
            ncl_object::cdr(&ctx, result),
            Ok(if end_kind == 2 { tail } else { end })
        );
    }
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
    assert!(ncl_object::pop_root(&mut ctx, value_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
}

#[test]
fn list_length_detects_cycles_at_each_position() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LIST-LENGTH", &[Word::NIL]),
        Word::fixnum(0)
    );
    for length in 1..=5 {
        let values: Vec<_> = (0..length).map(Word::fixnum).collect();
        let mut list = call(&runtime, &mut ctx, &functions, "LIST", &values);
        let root = ncl_object::push_root(&mut ctx, &mut list);
        assert_eq!(
            call(&runtime, &mut ctx, &functions, "LIST-LENGTH", &[list]),
            Word::fixnum(length)
        );
        let mut nodes = Vec::new();
        let mut cursor = list;
        while cursor.is_cons() {
            nodes.push(cursor);
            cursor = ncl_object::cdr(&ctx, cursor).unwrap_or_else(|error| panic!("cdr: {error:?}"));
        }
        let final_cons = *nodes.last().unwrap_or_else(|| panic!("missing last cons"));
        for &entry in &nodes {
            ncl_object::rplacd(&mut ctx, final_cons, entry)
                .unwrap_or_else(|error| panic!("rplacd: {error:?}"));
            assert_eq!(
                call(&runtime, &mut ctx, &functions, "LIST-LENGTH", &[list]),
                Word::NIL
            );
        }
        ncl_object::rplacd(&mut ctx, final_cons, Word::fixnum(42))
            .unwrap_or_else(|error| panic!("rplacd: {error:?}"));
        assert!(matches!(
            call_result(&runtime, &mut ctx, &functions, "LIST-LENGTH", &[list]),
            Err(ObjectError::TypeError)
        ));
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
}

#[test]
fn tailp_matches_each_reachable_tail_without_modifying_the_list() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "TAILP",
            &[Word::NIL, Word::NIL]
        ),
        Word::TRUE
    );
    for tail in [Word::NIL, Word::fixnum(42)] {
        for length in 1..=4 {
            let mut list = tail;
            let root = ncl_object::push_root(&mut ctx, &mut list);
            for value in 0..length {
                list = call(
                    &runtime,
                    &mut ctx,
                    &functions,
                    "CONS",
                    &[Word::fixnum(value), list],
                );
            }
            let mut cursor = list;
            while cursor.is_cons() {
                assert_eq!(
                    call(&runtime, &mut ctx, &functions, "TAILP", &[cursor, list]),
                    Word::TRUE
                );
                cursor =
                    ncl_object::cdr(&ctx, cursor).unwrap_or_else(|error| panic!("cdr: {error:?}"));
            }
            assert_eq!(
                call(&runtime, &mut ctx, &functions, "TAILP", &[tail, list]),
                Word::TRUE
            );
            assert_eq!(
                call(
                    &runtime,
                    &mut ctx,
                    &functions,
                    "TAILP",
                    &[Word::fixnum(99), list]
                ),
                Word::NIL
            );
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
    let mut cycle = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    let root = ncl_object::push_root(&mut ctx, &mut cycle);
    let last = ncl_object::cdr(&ctx, cycle).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    ncl_object::rplacd(&mut ctx, last, cycle).unwrap_or_else(|error| panic!("rplacd: {error:?}"));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "TAILP", &[last, cycle]),
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "TAILP", &[Word::NIL, cycle]),
        Word::NIL
    );
    assert!(ncl_object::pop_root(&mut ctx, root));
}

#[test]
fn tailp_compares_numeric_tails_with_eql() {
    let (runtime, mut ctx, functions) = setup();
    let mut first: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 80)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let first_root = ncl_object::push_root(&mut ctx, &mut first);
    let mut second: Word = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 80)
        .unwrap_or_else(|error| panic!("bignum: {error:?}"))
        .into();
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let list = call(&runtime, &mut ctx, &functions, "CONS", &[Word::NIL, first]);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "TAILP", &[second, list]),
        Word::TRUE
    );
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, first_root));
}

#[test]
fn revappend_copies_the_reversed_prefix_and_shares_the_tail() {
    let (runtime, mut ctx, functions) = setup();
    let mut tail = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(9), Word::NIL],
    );
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    for length in 0..=4 {
        for tail_kind in 0..3 {
            let values: Vec<_> = (0..length).map(Word::fixnum).collect();
            let mut list = call(&runtime, &mut ctx, &functions, "LIST", &values);
            let root = ncl_object::push_root(&mut ctx, &mut list);
            let end = match tail_kind {
                0 => Word::NIL,
                1 => Word::fixnum(42),
                _ => tail,
            };
            let mut result = call(&runtime, &mut ctx, &functions, "REVAPPEND", &[list, end]);
            for &expected in values.iter().rev() {
                assert_eq!(ncl_object::car(&ctx, result), Ok(expected));
                result =
                    ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
            }
            assert_eq!(result, if tail_kind == 2 { tail } else { end });
            assert_list(&ctx, list, &values);
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert!(matches!(
        call_result(&runtime, &mut ctx, &functions, "REVAPPEND", &[dotted, tail]),
        Err(ObjectError::TypeError)
    ));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
}

#[test]
fn revappend_preserves_heap_elements_and_tail_during_gc() {
    let (runtime, mut ctx, functions) = setup();
    let mut element = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::NIL],
    );
    let element_root = ncl_object::push_root(&mut ctx, &mut element);
    let mut tail = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(2), Word::NIL],
    );
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[element, Word::fixnum(3)],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(&runtime, &mut ctx, &functions, "REVAPPEND", &[list, tail]);
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(3)));
    let second = ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(ncl_object::car(&ctx, second), Ok(element));
    assert_eq!(ncl_object::cdr(&ctx, second), Ok(tail));
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
    assert!(ncl_object::pop_root(&mut ctx, element_root));
}

#[test]
fn nreconc_reuses_reversed_conses_and_attaches_the_tail() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "NRECONC",
            &[Word::NIL, Word::fixnum(99)]
        ),
        Word::fixnum(99)
    );
    for length in 1..=4 {
        let values: Vec<_> = (0..length).map(Word::fixnum).collect();
        let mut list = call(&runtime, &mut ctx, &functions, "LIST", &values);
        let root = ncl_object::push_root(&mut ctx, &mut list);
        let mut nodes = Vec::new();
        let mut cursor = list;
        while cursor.is_cons() {
            nodes.push(cursor);
            cursor = ncl_object::cdr(&ctx, cursor).unwrap_or_else(|error| panic!("cdr: {error:?}"));
        }
        let mut result = call(
            &runtime,
            &mut ctx,
            &functions,
            "NRECONC",
            &[list, Word::fixnum(42)],
        );
        for &node in nodes.iter().rev() {
            assert_eq!(result, node);
            result = ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
        }
        assert_eq!(result, Word::fixnum(42));
        assert!(ncl_object::pop_root(&mut ctx, root));
    }
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert!(matches!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "NRECONC",
            &[dotted, Word::NIL]
        ),
        Err(ObjectError::TypeError)
    ));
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

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Word {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .unwrap_or_else(|| panic!("missing KEYWORD package"));
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap_or_else(|error| panic!("intern {name}: {error:?}"))
        .0
}

fn package_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package_name: &str,
    name: &str,
) -> Word {
    let package = runtime
        .find_package(ctx, package_name)
        .unwrap_or_else(|| panic!("missing {package_name} package"));
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .unwrap_or_else(|error| panic!("intern {package_name}:{name}: {error:?}"))
        .0
}

fn assert_subst_type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    args: &[Word],
) {
    assert_eq!(
        call_result(runtime, ctx, functions, "SUBST", args),
        Err(ObjectError::TypeError)
    );
}

fn assert_tree_substitution_type_error(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    functions: &HashMap<String, FunctionObject>,
    name: &str,
    args: &[Word],
) {
    assert_eq!(
        call_result(runtime, ctx, functions, name, args),
        Err(ObjectError::TypeError)
    );
}

fn builtin_word(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Word {
    runtime
        .function(ctx, "COMMON-LISP", name)
        .unwrap_or_else(|| panic!("missing builtin {name}"))
}

#[test]
fn listp_accepts_a_dotted_cons() {
    let (runtime, mut ctx, functions) = setup();
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LISTP", &[dotted]),
        Word::TRUE
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LISTP", &[Word::fixnum(1)],),
        Word::NIL
    );
}

#[test]
fn nreverse_rejects_a_dotted_sequence() {
    let (runtime, mut ctx, functions) = setup();
    let dotted = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert!(matches!(
        call_result(&runtime, &mut ctx, &functions, "NREVERSE", &[dotted]),
        Err(ObjectError::TypeError)
    ));
}

#[test]
fn nreverse_reverses_simple_vectors() {
    let (runtime, mut ctx, functions) = setup();
    let vector = ncl_object::make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(1), Word::fixnum(2), Word::fixnum(3)],
    )
    .unwrap_or_else(|error| panic!("vector: {error:?}"));

    let reversed = call(&runtime, &mut ctx, &functions, "NREVERSE", &[vector]);

    assert!(matches!(
        ncl_object::classify_object(&ctx, reversed),
        ObjectRef::SimpleVector(_)
    ));
    assert_eq!(ncl_object::simple_vector_length(&ctx, reversed), Ok(3));
    assert_eq!(
        (0..3)
            .map(|index| ncl_object::simple_vector_ref(&ctx, reversed, index))
            .collect::<Result<Vec<_>, _>>(),
        Ok(vec![Word::fixnum(3), Word::fixnum(2), Word::fixnum(1)])
    );
}

#[test]
fn nreverse_reverses_strings() {
    let (runtime, mut ctx, functions) = setup();
    let string = ncl_object::make_string(&mut ctx, &runtime, &['a', 'b', 'c'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));

    let reversed = call(&runtime, &mut ctx, &functions, "NREVERSE", &[string]);

    assert!(matches!(
        ncl_object::classify_object(&ctx, reversed),
        ObjectRef::String(_)
    ));
    assert_eq!(ncl_object::string_length(&ctx, reversed), Ok(3));
    assert_eq!(
        (0..3)
            .map(|index| ncl_object::string_ref(&ctx, reversed, index))
            .collect::<Result<Vec<_>, _>>(),
        Ok(vec!['c', 'b', 'a'])
    );
}

#[test]
fn subst_replaces_nested_and_dotted_tree_parts_without_mutating_the_input() {
    let (runtime, mut ctx, functions) = setup();
    let inner = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    let tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[inner, Word::fixnum(3)],
    );

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[Word::fixnum(9), Word::fixnum(2), tree],
    );

    let result_inner =
        ncl_object::car(&ctx, result).unwrap_or_else(|error| panic!("result car: {error:?}"));
    assert_eq!(ncl_object::cdr(&ctx, result_inner), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, inner), Ok(Word::fixnum(2)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::fixnum(3)));
    assert_eq!(ncl_object::cdr(&ctx, tree), Ok(Word::fixnum(3)));
}

#[test]
fn subst_uses_test_key_and_test_not_on_subtrees() {
    let (runtime, mut ctx, functions) = setup();
    let mut root_tokens = Vec::new();
    let mut test = keyword(&mut ctx, &runtime, "TEST");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut test));
    let mut key = keyword(&mut ctx, &runtime, "KEY");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut test_not = keyword(&mut ctx, &runtime, "TEST-NOT");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut test_not));
    let mut equal = runtime
        .function(&mut ctx, "COMMON-LISP", "EQUAL")
        .unwrap_or_else(|| panic!("missing EQUAL builtin"));
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut equal));
    let mut car = runtime
        .function(&mut ctx, "COMMON-LISP", "CAR")
        .unwrap_or_else(|| panic!("missing CAR builtin"));
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut car));

    let mut old_pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut old_pair));
    let mut tree_pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut tree_pair));
    let mut tree = call(&runtime, &mut ctx, &functions, "LIST", &[tree_pair]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut tree));
    let mut replacement = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(8), Word::fixnum(9)],
    );
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut replacement));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "EQUAL",
            &[old_pair, tree_pair],
        ),
        Word::TRUE
    );
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[replacement, old_pair, tree, test, equal],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(replacement));
    assert_eq!(ncl_object::car(&ctx, tree), Ok(tree_pair));

    let mut keyed_tree = call(&runtime, &mut ctx, &functions, "LIST", &[Word::NIL]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut keyed_tree));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "CAR", &[keyed_tree]),
        Word::NIL
    );
    let keyed_result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[Word::fixnum(7), Word::NIL, keyed_tree, key, car],
    );
    assert_eq!(keyed_result, Word::fixnum(7));

    let nil_key_result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[Word::fixnum(7), Word::NIL, keyed_tree, key, Word::NIL],
    );
    assert_eq!(ncl_object::car(&ctx, nil_key_result), Ok(Word::fixnum(7)));
    assert_eq!(ncl_object::cdr(&ctx, nil_key_result), Ok(Word::fixnum(7)));

    let mut old = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut old));
    let mut test_not_tree = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut test_not_tree));
    let test_not_result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[Word::fixnum(6), old, test_not_tree, test_not, equal],
    );
    assert_eq!(ncl_object::car(&ctx, test_not_result), Ok(Word::fixnum(6)));
    assert_eq!(ncl_object::cdr(&ctx, test_not_result), Ok(Word::fixnum(6)));
    for token in root_tokens.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn subst_propagates_key_errors_from_nested_candidates() {
    let (runtime, mut ctx, functions) = setup();
    let mut tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::NIL],
    );
    let tree_root = ncl_object::push_root(&mut ctx, &mut tree);
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    let key_root = ncl_object::push_root(&mut ctx, &mut key_keyword);
    let mut car = builtin_word(&mut ctx, &runtime, "CAR");
    let car_root = ncl_object::push_root(&mut ctx, &mut car);

    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "SUBST",
            &[Word::fixnum(9), Word::fixnum(2), tree, key_keyword, car],
        ),
        Err(ObjectError::TypeError)
    );

    assert!(ncl_object::pop_root(&mut ctx, car_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
    assert!(ncl_object::pop_root(&mut ctx, tree_root));
}

#[test]
fn subst_checks_keyword_arguments() {
    let (runtime, mut ctx, functions) = setup();
    let mut root_tokens = Vec::new();
    let mut tree = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut tree));
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN-KEY");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut unknown));
    let mut lower_case_key = keyword(&mut ctx, &runtime, "key");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut lower_case_key));
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .unwrap_or_else(|| panic!("missing COMMON-LISP package"));
    let (mut common_lisp_key, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "KEY")
        .unwrap_or_else(|error| panic!("intern COMMON-LISP:KEY: {error:?}"));
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut common_lisp_key));
    let mut key = keyword(&mut ctx, &runtime, "KEY");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut test = keyword(&mut ctx, &runtime, "TEST");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut test));
    let mut test_not = keyword(&mut ctx, &runtime, "TEST-NOT");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut test_not));
    let mut atom = builtin_word(&mut ctx, &runtime, "ATOM");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut atom));
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[Word::fixnum(7), Word::fixnum(1)],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[Word::fixnum(7), Word::fixnum(1), tree, key],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[Word::fixnum(7), Word::fixnum(1), tree, Word::fixnum(99)],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[Word::fixnum(7), Word::fixnum(1), tree, unknown, Word::TRUE],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[Word::fixnum(7), Word::fixnum(1), tree, lower_case_key, atom],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[
            Word::fixnum(7),
            Word::fixnum(1),
            tree,
            common_lisp_key,
            atom,
        ],
    );
    assert_subst_type_error(
        &runtime,
        &mut ctx,
        &functions,
        &[
            Word::fixnum(7),
            Word::fixnum(1),
            tree,
            test,
            atom,
            test_not,
            atom,
        ],
    );

    for token in root_tokens.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn subst_if_uses_keyed_tree_candidates_without_mutating_the_input() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut tree));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut listp = builtin_word(&mut ctx, &runtime, "LISTP");
    roots.push(ncl_object::push_root(&mut ctx, &mut listp));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST-IF",
        &[Word::fixnum(9), listp, tree, key_keyword, listp],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::car(&ctx, tree), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, tree), Ok(Word::fixnum(2)));

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn subst_if_not_matches_false_keyed_predicates_without_mutating_the_input() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut leaf = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut leaf));
    let mut tree = call(&runtime, &mut ctx, &functions, "CONS", &[leaf, Word::NIL]);
    roots.push(ncl_object::push_root(&mut ctx, &mut tree));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut car = builtin_word(&mut ctx, &runtime, "CAR");
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut listp = builtin_word(&mut ctx, &runtime, "LISTP");
    roots.push(ncl_object::push_root(&mut ctx, &mut listp));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST-IF-NOT",
        &[Word::fixnum(9), listp, tree, key_keyword, car],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::NIL));
    assert_eq!(ncl_object::car(&ctx, tree), Ok(leaf));
    assert_eq!(ncl_object::cdr(&ctx, tree), Ok(Word::NIL));
    assert_eq!(ncl_object::car(&ctx, leaf), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, leaf), Ok(Word::fixnum(2)));

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsubst_mutates_conses_and_matches_subst_with_key_and_test() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut original = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original));
    let mut mutated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut test_keyword = keyword(&mut ctx, &runtime, "TEST");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_keyword));
    let mut consp = builtin_word(&mut ctx, &runtime, "CONSP");
    roots.push(ncl_object::push_root(&mut ctx, &mut consp));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    let expected = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[
            Word::fixnum(9),
            Word::NIL,
            original,
            key_keyword,
            consp,
            test_keyword,
            equal,
        ],
    );
    let mut expected = expected;
    roots.push(ncl_object::push_root(&mut ctx, &mut expected));
    assert_eq!(ncl_object::car(&ctx, original), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, original), Ok(Word::fixnum(2)));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBST",
        &[
            Word::fixnum(9),
            Word::NIL,
            mutated,
            key_keyword,
            consp,
            test_keyword,
            equal,
        ],
    );
    assert_eq!(result, mutated);
    assert_eq!(ncl_object::car(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[expected, result]),
        Word::TRUE
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsubst_mutates_conses_and_matches_subst_with_key_and_test_not() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut original = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original));
    let mut mutated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut test_not_keyword = keyword(&mut ctx, &runtime, "TEST-NOT");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not_keyword));
    let mut consp = builtin_word(&mut ctx, &runtime, "CONSP");
    roots.push(ncl_object::push_root(&mut ctx, &mut consp));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    let expected = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[
            Word::fixnum(9),
            Word::TRUE,
            original,
            key_keyword,
            consp,
            test_not_keyword,
            equal,
        ],
    );
    let mut expected = expected;
    roots.push(ncl_object::push_root(&mut ctx, &mut expected));
    assert_eq!(ncl_object::car(&ctx, original), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, original), Ok(Word::fixnum(2)));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBST",
        &[
            Word::fixnum(9),
            Word::TRUE,
            mutated,
            key_keyword,
            consp,
            test_not_keyword,
            equal,
        ],
    );
    assert_eq!(result, mutated);
    assert_eq!(ncl_object::car(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[expected, result]),
        Word::TRUE
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsubst_if_mutates_conses_and_matches_subst_if() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut original = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original));
    let mut mutated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut listp = builtin_word(&mut ctx, &runtime, "LISTP");
    roots.push(ncl_object::push_root(&mut ctx, &mut listp));

    let expected = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST-IF",
        &[Word::fixnum(9), listp, original, key_keyword, listp],
    );
    let mut expected = expected;
    roots.push(ncl_object::push_root(&mut ctx, &mut expected));
    assert_eq!(ncl_object::car(&ctx, original), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, original), Ok(Word::fixnum(2)));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBST-IF",
        &[Word::fixnum(9), listp, mutated, key_keyword, listp],
    );
    assert_eq!(result, mutated);
    assert_eq!(ncl_object::car(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[expected, result]),
        Word::TRUE
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsubst_if_not_mutates_conses_and_matches_subst_if_not() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut original_leaf = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original_leaf));
    let mut original = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[original_leaf, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original));
    let mut mutated_leaf = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated_leaf));
    let mut mutated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[mutated_leaf, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut car = builtin_word(&mut ctx, &runtime, "CAR");
    roots.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut listp = builtin_word(&mut ctx, &runtime, "LISTP");
    roots.push(ncl_object::push_root(&mut ctx, &mut listp));

    let expected = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST-IF-NOT",
        &[Word::fixnum(9), listp, original, key_keyword, car],
    );
    let mut expected = expected;
    roots.push(ncl_object::push_root(&mut ctx, &mut expected));
    assert_eq!(ncl_object::car(&ctx, original), Ok(original_leaf));
    assert_eq!(ncl_object::car(&ctx, original_leaf), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, original_leaf), Ok(Word::fixnum(2)));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBST-IF-NOT",
        &[Word::fixnum(9), listp, mutated, key_keyword, car],
    );
    assert_eq!(result, mutated);
    assert_eq!(ncl_object::car(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, mutated), Ok(Word::NIL));
    assert_eq!(ncl_object::car(&ctx, original), Ok(original_leaf));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[expected, result]),
        Word::TRUE
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn sublis_uses_first_alist_match_and_test_argument_order() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut first_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(10)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut first_entry));
    let mut second_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(20)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut second_entry));
    let mut duplicate_alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[first_entry, second_entry],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut duplicate_alist));
    let mut test_keyword = keyword(&mut ctx, &runtime, "TEST");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_keyword));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "SUBLIS",
            &[duplicate_alist, Word::fixnum(3), test_keyword, equal],
        ),
        Word::fixnum(10)
    );

    // The test receives the tree element first and the alist key second.
    let mut order_key = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(3)]);
    roots.push(ncl_object::push_root(&mut ctx, &mut order_key));
    let mut order_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[order_key, Word::fixnum(9)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut order_entry));
    let mut order_alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[order_entry, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut order_alist));
    let mut member = builtin_word(&mut ctx, &runtime, "MEMBER");
    roots.push(ncl_object::push_root(&mut ctx, &mut member));
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "SUBLIS",
            &[order_alist, Word::fixnum(3), test_keyword, member],
        ),
        Word::fixnum(9)
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn sublis_keys_only_tree_candidates_with_test_and_test_not() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut test_keyword = keyword(&mut ctx, &runtime, "TEST");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_keyword));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    let mut keyed_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(9)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut keyed_entry));
    let mut keyed_alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[keyed_entry, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut keyed_alist));
    let mut tree_candidate = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(4)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut tree_candidate));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut car = builtin_word(&mut ctx, &runtime, "CAR");
    roots.push(ncl_object::push_root(&mut ctx, &mut car));

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "SUBLIS",
            &[
                keyed_alist,
                tree_candidate,
                key_keyword,
                car,
                test_keyword,
                equal,
            ],
        ),
        Word::fixnum(9)
    );
    assert_eq!(ncl_object::car(&ctx, tree_candidate), Ok(Word::fixnum(3)));
    assert_eq!(ncl_object::cdr(&ctx, tree_candidate), Ok(Word::fixnum(4)));

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn sublis_applies_test_not_after_key() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    let mut not_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::TRUE, Word::fixnum(9)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut not_entry));
    let mut not_alist = call(&runtime, &mut ctx, &functions, "LIST", &[not_entry]);
    roots.push(ncl_object::push_root(&mut ctx, &mut not_alist));
    let mut not_tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut not_tree));
    let mut test_not_keyword = keyword(&mut ctx, &runtime, "TEST-NOT");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not_keyword));
    let mut consp = builtin_word(&mut ctx, &runtime, "CONSP");
    roots.push(ncl_object::push_root(&mut ctx, &mut consp));
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBLIS",
        &[
            not_alist,
            not_tree,
            key_keyword,
            consp,
            test_not_keyword,
            equal,
        ],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::car(&ctx, not_tree), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, not_tree), Ok(Word::fixnum(2)));

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsublis_mutates_conses_and_matches_sublis_with_test_not() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut alist_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::TRUE, Word::fixnum(9)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut alist_entry));
    let mut alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[alist_entry, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut alist));
    let mut original = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut original));
    let mut mutated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut mutated));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut test_not_keyword = keyword(&mut ctx, &runtime, "TEST-NOT");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not_keyword));
    let mut consp = builtin_word(&mut ctx, &runtime, "CONSP");
    roots.push(ncl_object::push_root(&mut ctx, &mut consp));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    let expected = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBLIS",
        &[alist, original, key_keyword, consp, test_not_keyword, equal],
    );
    let mut expected = expected;
    roots.push(ncl_object::push_root(&mut ctx, &mut expected));
    assert_eq!(ncl_object::car(&ctx, original), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, original), Ok(Word::fixnum(2)));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBLIS",
        &[alist, mutated, key_keyword, consp, test_not_keyword, equal],
    );
    assert_eq!(result, mutated);
    assert_eq!(ncl_object::car(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(ncl_object::cdr(&ctx, mutated), Ok(Word::fixnum(9)));
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "EQUAL", &[expected, result]),
        Word::TRUE
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsublis_uses_first_alist_match() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut first_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(10)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut first_entry));
    let mut second_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(20)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut second_entry));
    let mut rest = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[second_entry, Word::NIL],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut rest));
    let mut ordered_alist = call(&runtime, &mut ctx, &functions, "CONS", &[first_entry, rest]);
    roots.push(ncl_object::push_root(&mut ctx, &mut ordered_alist));
    let mut test_keyword = keyword(&mut ctx, &runtime, "TEST");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_keyword));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "NSUBLIS",
            &[ordered_alist, Word::fixnum(3), test_keyword, equal],
        ),
        Word::fixnum(10)
    );

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn nsublis_keys_only_tree_candidates() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(9)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut entry));
    let mut alist = call(&runtime, &mut ctx, &functions, "LIST", &[entry]);
    roots.push(ncl_object::push_root(&mut ctx, &mut alist));
    let mut tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(3), Word::fixnum(4)],
    );
    roots.push(ncl_object::push_root(&mut ctx, &mut tree));
    let mut key_keyword = keyword(&mut ctx, &runtime, "KEY");
    roots.push(ncl_object::push_root(&mut ctx, &mut key_keyword));
    let mut consp = builtin_word(&mut ctx, &runtime, "CONSP");
    roots.push(ncl_object::push_root(&mut ctx, &mut consp));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBLIS",
        &[alist, tree, key_keyword, consp],
    );
    assert_eq!(result, tree);
    assert_eq!(ncl_object::car(&ctx, tree), Ok(Word::fixnum(3)));
    assert_eq!(ncl_object::cdr(&ctx, tree), Ok(Word::fixnum(4)));

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn sublis_and_nsublis_skip_nil_alist_entries() {
    let (runtime, mut ctx, functions) = setup();
    let mut nil_key_entry = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::NIL, Word::fixnum(7)],
    );
    let entry_root = ncl_object::push_root(&mut ctx, &mut nil_key_entry);
    let mut alist = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::NIL, nil_key_entry],
    );
    let alist_root = ncl_object::push_root(&mut ctx, &mut alist);
    let mut tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::NIL, Word::NIL],
    );
    let tree_root = ncl_object::push_root(&mut ctx, &mut tree);

    let mut result = call(&runtime, &mut ctx, &functions, "SUBLIS", &[alist, tree]);
    let result_root = ncl_object::push_root(&mut ctx, &mut result);
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(7)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::fixnum(7)));

    let mut destructive_tree = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::NIL, Word::NIL],
    );
    let destructive_tree_root = ncl_object::push_root(&mut ctx, &mut destructive_tree);
    let mut destructive_result = call(
        &runtime,
        &mut ctx,
        &functions,
        "NSUBLIS",
        &[alist, destructive_tree],
    );
    let destructive_result_root = ncl_object::push_root(&mut ctx, &mut destructive_result);
    assert_eq!(destructive_result, destructive_tree);
    assert_eq!(ncl_object::car(&ctx, destructive_tree), Ok(Word::fixnum(7)));
    assert_eq!(ncl_object::cdr(&ctx, destructive_tree), Ok(Word::fixnum(7)));

    assert!(ncl_object::pop_root(&mut ctx, destructive_result_root));
    assert!(ncl_object::pop_root(&mut ctx, destructive_tree_root));
    assert!(ncl_object::pop_root(&mut ctx, result_root));
    assert!(ncl_object::pop_root(&mut ctx, tree_root));
    assert!(ncl_object::pop_root(&mut ctx, alist_root));
    assert!(ncl_object::pop_root(&mut ctx, entry_root));
}

#[test]
fn tree_substitution_rejects_conflicting_and_predicate_test_options() {
    let (runtime, mut ctx, functions) = setup();
    let mut roots = Vec::new();
    let mut test_keyword = keyword(&mut ctx, &runtime, "TEST");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_keyword));
    let mut test_not_keyword = keyword(&mut ctx, &runtime, "TEST-NOT");
    roots.push(ncl_object::push_root(&mut ctx, &mut test_not_keyword));
    let mut equal = builtin_word(&mut ctx, &runtime, "EQUAL");
    roots.push(ncl_object::push_root(&mut ctx, &mut equal));

    for name in ["SUBST", "NSUBST"] {
        assert_tree_substitution_type_error(
            &runtime,
            &mut ctx,
            &functions,
            name,
            &[
                Word::fixnum(9),
                Word::fixnum(1),
                Word::fixnum(1),
                test_keyword,
                equal,
                test_not_keyword,
                equal,
            ],
        );
    }
    for name in ["SUBST-IF", "SUBST-IF-NOT", "NSUBST-IF", "NSUBST-IF-NOT"] {
        assert_tree_substitution_type_error(
            &runtime,
            &mut ctx,
            &functions,
            name,
            &[
                Word::fixnum(9),
                equal,
                Word::fixnum(1),
                test_keyword,
                equal,
                test_not_keyword,
                equal,
            ],
        );
        assert_tree_substitution_type_error(
            &runtime,
            &mut ctx,
            &functions,
            name,
            &[Word::fixnum(9), equal, Word::fixnum(1), test_keyword, equal],
        );
        assert_tree_substitution_type_error(
            &runtime,
            &mut ctx,
            &functions,
            name,
            &[
                Word::fixnum(9),
                equal,
                Word::fixnum(1),
                test_not_keyword,
                equal,
            ],
        );
    }
    for name in ["SUBLIS", "NSUBLIS"] {
        assert_tree_substitution_type_error(
            &runtime,
            &mut ctx,
            &functions,
            name,
            &[
                Word::NIL,
                Word::fixnum(1),
                test_keyword,
                equal,
                test_not_keyword,
                equal,
            ],
        );
    }

    for token in roots.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn subst_uses_the_first_duplicate_keyword() {
    let (runtime, mut ctx, functions) = setup();
    let mut tree = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    let tree_root = ncl_object::push_root(&mut ctx, &mut tree);
    let mut key = keyword(&mut ctx, &runtime, "KEY");
    let key_root = ncl_object::push_root(&mut ctx, &mut key);
    let mut atom = builtin_word(&mut ctx, &runtime, "ATOM");
    let atom_root = ncl_object::push_root(&mut ctx, &mut atom);
    let mut listp = builtin_word(&mut ctx, &runtime, "LISTP");
    let listp_root = ncl_object::push_root(&mut ctx, &mut listp);

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[Word::fixnum(7), Word::TRUE, tree, key, atom, key, listp],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(7)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::fixnum(7)));

    assert!(ncl_object::pop_root(&mut ctx, listp_root));
    assert!(ncl_object::pop_root(&mut ctx, atom_root));
    assert!(ncl_object::pop_root(&mut ctx, key_root));
    assert!(ncl_object::pop_root(&mut ctx, tree_root));
}

#[test]
fn subst_allows_unknown_keywords_when_requested() {
    let (runtime, mut ctx, functions) = setup();
    let mut tree = call(&runtime, &mut ctx, &functions, "LIST", &[Word::fixnum(1)]);
    let tree_root = ncl_object::push_root(&mut ctx, &mut tree);
    let mut unknown = keyword(&mut ctx, &runtime, "UNKNOWN-KEY");
    let unknown_root = ncl_object::push_root(&mut ctx, &mut unknown);
    let mut allow_other_keys = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS");
    let allow_root = ncl_object::push_root(&mut ctx, &mut allow_other_keys);

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBST",
        &[
            Word::fixnum(7),
            Word::fixnum(2),
            tree,
            unknown,
            Word::TRUE,
            allow_other_keys,
            Word::TRUE,
        ],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::NIL));

    assert!(ncl_object::pop_root(&mut ctx, allow_root));
    assert!(ncl_object::pop_root(&mut ctx, unknown_root));
    assert!(ncl_object::pop_root(&mut ctx, tree_root));
}

#[test]
fn append_returns_an_atomic_last_argument_and_rejects_dotted_prefixes() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let tail = Word::fixnum(9);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "APPEND", &[]),
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "APPEND", &[tail]),
        tail
    );

    let first = call(&runtime, &mut ctx, &functions, "LIST", &[one, two]);
    let mut first = first;
    let first_root = ncl_object::push_root(&mut ctx, &mut first);
    let second = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[three, Word::fixnum(4)],
    );
    let mut second = second;
    let second_root = ncl_object::push_root(&mut ctx, &mut second);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "APPEND",
        &[first, second, tail],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(one));
    let result_second =
        ncl_object::cdr(&ctx, result).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(ncl_object::car(&ctx, result_second), Ok(two));
    let result_third =
        ncl_object::cdr(&ctx, result_second).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(ncl_object::car(&ctx, result_third), Ok(three));
    let result_fourth =
        ncl_object::cdr(&ctx, result_third).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(ncl_object::car(&ctx, result_fourth), Ok(Word::fixnum(4)));
    assert_eq!(ncl_object::cdr(&ctx, result_fourth), Ok(tail));
    assert_list(&ctx, first, &[one, two]);
    assert_list(&ctx, second, &[three, Word::fixnum(4)]);

    let dotted = call(&runtime, &mut ctx, &functions, "CONS", &[one, tail]);
    assert!(matches!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "APPEND",
            &[dotted, Word::NIL]
        ),
        Err(ObjectError::TypeError)
    ));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, first_root));
}

#[test]
fn last_handles_fixnum_counts() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    let last_result = call(&runtime, &mut ctx, &functions, "LAST", &[list]);
    assert_list(&ctx, last_result, &[three]);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[list, Word::fixnum(0)]
        ),
        Word::NIL
    );
    let last_two = call(
        &runtime,
        &mut ctx,
        &functions,
        "LAST",
        &[list, Word::fixnum(2)],
    );
    assert_list(&ctx, last_two, &[two, three]);
    let last_too_many = call(
        &runtime,
        &mut ctx,
        &functions,
        "LAST",
        &[list, Word::fixnum(4)],
    );
    assert_list(&ctx, last_too_many, &[one, two, three]);
    assert!(matches!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[list, Word::fixnum(-1)]
        ),
        Err(ObjectError::TypeError)
    ));

    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn last_handles_bignum_counts() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    let bignum_count = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 62)
        .unwrap_or_else(|error| panic!("bignum count: {error:?}"))
        .into();
    let last_bignum_count = call(
        &runtime,
        &mut ctx,
        &functions,
        "LAST",
        &[list, bignum_count],
    );
    assert_list(&ctx, last_bignum_count, &[one, two, three]);

    let saturated_count =
        ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &[0, 0, 0, 0, 1])
            .unwrap_or_else(|error| panic!("saturated bignum count: {error:?}"))
            .into();
    let last_saturated_count = call(
        &runtime,
        &mut ctx,
        &functions,
        "LAST",
        &[list, saturated_count],
    );
    assert_list(&ctx, last_saturated_count, &[one, two, three]);

    let negative_count = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, -1)
        .unwrap_or_else(|error| panic!("negative bignum count: {error:?}"))
        .into();
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[list, negative_count]
        ),
        Err(ObjectError::TypeError)
    );

    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn butlast_handles_fixnum_and_bignum_counts() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    let butlast = call(&runtime, &mut ctx, &functions, "BUTLAST", &[list]);
    assert_list(&ctx, butlast, &[one, two]);
    assert_list(&ctx, list, &[one, two, three]);
    let butlast_zero = call(
        &runtime,
        &mut ctx,
        &functions,
        "BUTLAST",
        &[list, Word::fixnum(0)],
    );
    assert_list(&ctx, butlast_zero, &[one, two, three]);
    assert_ne!(butlast_zero, list);
    let butlast_two = call(
        &runtime,
        &mut ctx,
        &functions,
        "BUTLAST",
        &[list, Word::fixnum(2)],
    );
    assert_list(&ctx, butlast_two, &[one]);
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, Word::fixnum(4)],
        ),
        Word::NIL
    );

    let bignum_count = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, 1_i128 << 62)
        .unwrap_or_else(|error| panic!("bignum count: {error:?}"))
        .into();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, bignum_count]
        ),
        Word::NIL
    );

    let saturated_count =
        ncl_object::make_bignum_from_limbs(&mut ctx, &runtime, false, &[0, 0, 0, 0, 1])
            .unwrap_or_else(|error| panic!("saturated bignum count: {error:?}"))
            .into();
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, saturated_count]
        ),
        Word::NIL
    );

    let negative_count = ncl_object::make_bignum_from_i128(&mut ctx, &runtime, -1)
        .unwrap_or_else(|error| panic!("negative bignum count: {error:?}"))
        .into();
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, negative_count]
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, Word::fixnum(-1)]
        ),
        Err(ObjectError::TypeError)
    );

    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn last_and_butlast_handle_empty_and_exact_length() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[list, Word::fixnum(3)],
        ),
        list
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[list, Word::fixnum(3)],
        ),
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LAST", &[Word::NIL]),
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[Word::NIL, Word::fixnum(0)],
        ),
        Word::NIL
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "BUTLAST", &[Word::NIL]),
        Word::NIL
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "BUTLAST",
            &[Word::NIL, Word::fixnum(0)],
        ),
        Word::NIL
    );

    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn last_and_butlast_handle_dotted_lists() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    let mut dotted = call(&runtime, &mut ctx, &functions, "CONS", &[one, two]);
    let dotted_root = ncl_object::push_root(&mut ctx, &mut dotted);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "LAST", &[dotted]),
        dotted
    );
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[dotted, Word::fixnum(0)],
        ),
        two
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "BUTLAST", &[dotted]),
        Word::NIL
    );
    assert!(matches!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "LAST",
            &[list, Word::fixnum(-1)],
        ),
        Err(ObjectError::TypeError)
    ));
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "BUTLAST", &[Word::TRUE]),
        Err(ObjectError::TypeError)
    );

    assert!(ncl_object::pop_root(&mut ctx, dotted_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn butlast_copies_dotted_prefixes_for_each_count() {
    let (runtime, mut ctx, functions) = setup();
    for length in 1_usize..=4 {
        let values: Vec<_> = (0..length)
            .map(|value| {
                Word::fixnum(
                    i64::try_from(value).unwrap_or_else(|error| panic!("value: {error:?}")),
                )
            })
            .collect();
        for count in 0..=length + 1 {
            let mut list = Word::fixnum(42);
            let root = ncl_object::push_root(&mut ctx, &mut list);
            for &value in values.iter().rev() {
                list = call(&runtime, &mut ctx, &functions, "CONS", &[value, list]);
            }
            let count_word = Word::fixnum(
                i64::try_from(count).unwrap_or_else(|error| panic!("count: {error:?}")),
            );
            let result = call(
                &runtime,
                &mut ctx,
                &functions,
                "BUTLAST",
                &[list, count_word],
            );
            let expected: Vec<_> = values
                .iter()
                .copied()
                .take(length.saturating_sub(count))
                .collect();
            let mut copied = result;
            for &value in &expected {
                assert_eq!(ncl_object::car(&ctx, copied), Ok(value));
                copied =
                    ncl_object::cdr(&ctx, copied).unwrap_or_else(|error| panic!("cdr: {error:?}"));
            }
            assert_eq!(
                copied,
                if count == 0 {
                    Word::fixnum(42)
                } else {
                    Word::NIL
                }
            );
            let mut cursor = list;
            for &value in &values {
                assert_eq!(ncl_object::car(&ctx, cursor), Ok(value));
                cursor =
                    ncl_object::cdr(&ctx, cursor).unwrap_or_else(|error| panic!("cdr: {error:?}"));
            }
            assert_eq!(cursor, Word::fixnum(42));
            assert!(ncl_object::pop_root(&mut ctx, root));
        }
    }
}

#[test]
fn butlast_preserves_heap_dotted_tail_during_gc() {
    let (runtime, mut ctx, functions) = setup();
    let mut tail = ncl_object::make_string(&mut ctx, &runtime, &['x'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    let mut list = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), tail],
    );
    let list_root = ncl_object::push_root(&mut ctx, &mut list);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "BUTLAST",
        &[list, Word::fixnum(0)],
    );
    assert_ne!(result, list);
    assert_eq!(ncl_object::car(&ctx, result), Ok(Word::fixnum(1)));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(tail));
    assert_eq!(ncl_object::cdr(&ctx, list), Ok(tail));
    ctx.set_gc_stress(false);
    ctx.set_strict_forwarding(false);
    assert!(ncl_object::pop_root(&mut ctx, list_root));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
}

#[test]
fn nconc_links_multi_cons_dotted_prefixes_and_skips_nil() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let four = Word::fixnum(4);
    let five = Word::fixnum(5);
    let six = Word::fixnum(6);

    assert_eq!(
        call(&runtime, &mut ctx, &functions, "NCONC", &[]),
        Word::NIL
    );
    assert_eq!(call(&runtime, &mut ctx, &functions, "NCONC", &[two]), two);

    let first_dotted_last_cons = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[two, Word::fixnum(90)],
    );
    let first_dotted_prefix = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[one, first_dotted_last_cons],
    );
    let mut first_dotted_prefix = first_dotted_prefix;
    let first_root = ncl_object::push_root(&mut ctx, &mut first_dotted_prefix);
    let first_dotted_last_cons =
        ncl_object::cdr(&ctx, first_dotted_prefix).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(
        ncl_object::cdr(&ctx, first_dotted_last_cons),
        Ok(Word::fixnum(90))
    );

    let second_dotted_last_cons = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[four, Word::fixnum(91)],
    );
    let second_dotted_prefix = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[three, second_dotted_last_cons],
    );
    let mut second_dotted_prefix = second_dotted_prefix;
    let second_root = ncl_object::push_root(&mut ctx, &mut second_dotted_prefix);
    let second_dotted_last_cons = ncl_object::cdr(&ctx, second_dotted_prefix)
        .unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(
        ncl_object::cdr(&ctx, second_dotted_last_cons),
        Ok(Word::fixnum(91))
    );

    let tail = call(&runtime, &mut ctx, &functions, "LIST", &[five, six]);
    let mut tail = tail;
    let tail_root = ncl_object::push_root(&mut ctx, &mut tail);
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "NCONC", &[Word::NIL, tail]),
        tail
    );

    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            &functions,
            "NCONC",
            &[first_dotted_prefix, Word::NIL, second_dotted_prefix, tail]
        ),
        first_dotted_prefix
    );
    let first_last_cons =
        ncl_object::cdr(&ctx, first_dotted_prefix).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    let first_link =
        ncl_object::cdr(&ctx, first_last_cons).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(first_link, second_dotted_prefix);
    let second_last_cons = ncl_object::cdr(&ctx, second_dotted_prefix)
        .unwrap_or_else(|error| panic!("cdr: {error:?}"));
    let second_link =
        ncl_object::cdr(&ctx, second_last_cons).unwrap_or_else(|error| panic!("cdr: {error:?}"));
    assert_eq!(second_link, tail);
    assert_list(
        &ctx,
        first_dotted_prefix,
        &[one, two, three, four, five, six],
    );

    assert!(matches!(
        call_result(&runtime, &mut ctx, &functions, "NCONC", &[two, tail]),
        Err(ObjectError::TypeError)
    ));
    assert!(ncl_object::pop_root(&mut ctx, tail_root));
    assert!(ncl_object::pop_root(&mut ctx, second_root));
    assert!(ncl_object::pop_root(&mut ctx, first_root));
}

#[test]
fn remove_preserves_positional_symbols_named_like_keywords() {
    let (runtime, mut ctx, functions) = setup();
    let mut root_tokens = Vec::new();
    let mut key = package_symbol(&mut ctx, &runtime, "COMMON-LISP-USER", "KEY");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut key));
    let mut a = package_symbol(&mut ctx, &runtime, "COMMON-LISP-USER", "A");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut a));
    let mut sequence = call(&runtime, &mut ctx, &functions, "LIST", &[key, a]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut sequence));

    let result = call(&runtime, &mut ctx, &functions, "REMOVE", &[key, sequence]);
    assert_eq!(ncl_object::car(&ctx, result), Ok(a));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::NIL));

    for token in root_tokens.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn remove_matches_option_names_only_in_the_keyword_package() {
    let (runtime, mut ctx, functions) = setup();
    let mut root_tokens = Vec::new();
    let mut a = package_symbol(&mut ctx, &runtime, "COMMON-LISP-USER", "A");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut a));
    let mut b = package_symbol(&mut ctx, &runtime, "COMMON-LISP-USER", "B");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut b));
    let mut non_keyword_key = package_symbol(&mut ctx, &runtime, "COMMON-LISP-USER", "KEY");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut non_keyword_key));
    let mut sequence = call(&runtime, &mut ctx, &functions, "LIST", &[a, b]);
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut sequence));
    let mut car = builtin_word(&mut ctx, &runtime, "CAR");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut car));
    let mut allow_other_keys = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut allow_other_keys));

    let result = call(
        &runtime,
        &mut ctx,
        &functions,
        "REMOVE",
        &[
            a,
            sequence,
            non_keyword_key,
            car,
            allow_other_keys,
            Word::TRUE,
        ],
    );
    assert_eq!(ncl_object::car(&ctx, result), Ok(b));
    assert_eq!(ncl_object::cdr(&ctx, result), Ok(Word::NIL));

    for token in root_tokens.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn selection_rejects_non_symbol_keyword_arguments_as_program_error() {
    let (runtime, mut ctx, functions) = setup();
    ncl_conditions::register(&runtime, &mut ctx)
        .unwrap_or_else(|error| panic!("conditions: {error:?}"));
    let mut root_tokens = Vec::new();
    let mut sequence = call(
        &runtime,
        &mut ctx,
        &functions,
        "LIST",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut sequence));
    let mut allow_other_keys = keyword(&mut ctx, &runtime, "ALLOW-OTHER-KEYS");
    root_tokens.push(ncl_object::push_root(&mut ctx, &mut allow_other_keys));

    for (name, args) in [
        (
            "REMOVE",
            vec![
                Word::fixnum(1),
                sequence,
                Word::fixnum(3),
                Word::fixnum(4),
                allow_other_keys,
                Word::TRUE,
            ],
        ),
        (
            "SUBST",
            vec![
                Word::fixnum(9),
                Word::fixnum(1),
                sequence,
                Word::fixnum(3),
                Word::fixnum(4),
                allow_other_keys,
                Word::TRUE,
            ],
        ),
    ] {
        assert_eq!(
            call_result(&runtime, &mut ctx, &functions, name, &args),
            Err(ObjectError::TypeError),
            "{name} should reject a non-symbol keyword argument",
        );
        let mut condition = ctx
            .take_pending_condition()
            .unwrap_or_else(|| panic!("{name} did not signal a PROGRAM-ERROR condition"));
        let condition_token = ncl_object::push_root(&mut ctx, &mut condition);
        let class = ncl_conditions::condition_class_of(&ctx, condition)
            .unwrap_or_else(|error| panic!("condition class: {error:?}"));
        let program_error = ncl_conditions::condition_class(&mut ctx, &runtime, "PROGRAM-ERROR")
            .unwrap_or_else(|| panic!("missing PROGRAM-ERROR class"));
        assert_eq!(class, program_error, "{name} condition class");
        assert!(ncl_object::pop_root(&mut ctx, condition_token));
    }

    for token in root_tokens.into_iter().rev() {
        assert!(ncl_object::pop_root(&mut ctx, token));
    }
}

#[test]
fn endp_accepts_nil_and_cons_and_rejects_an_atom() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "ENDP", &[Word::NIL]),
        Word::TRUE
    );

    let cons = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), Word::fixnum(2)],
    );
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "ENDP", &[cons]),
        Word::NIL
    );
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "ENDP", &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn rest_returns_the_tail_of_a_list_and_rejects_an_atom() {
    let (runtime, mut ctx, functions) = setup();
    assert_eq!(
        call(&runtime, &mut ctx, &functions, "REST", &[Word::NIL]),
        Word::NIL
    );

    let tail = Word::fixnum(2);
    let cons = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[Word::fixnum(1), tail],
    );
    assert_eq!(call(&runtime, &mut ctx, &functions, "REST", &[cons]), tail);
    assert_eq!(
        call_result(&runtime, &mut ctx, &functions, "REST", &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn concatenate_builds_list_vector_and_string_and_rejects_bad_types() {
    let (runtime, mut ctx, functions) = setup();
    let list_type = package_symbol(&mut ctx, &runtime, "COMMON-LISP", "LIST");
    let vector_type = package_symbol(&mut ctx, &runtime, "COMMON-LISP", "VECTOR");
    let string_type = package_symbol(&mut ctx, &runtime, "COMMON-LISP", "STRING");
    let unknown_type = package_symbol(
        &mut ctx,
        &runtime,
        "COMMON-LISP",
        "CONCATENATE-UNKNOWN-TYPE",
    );
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    let list_result = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONCATENATE",
        &[list_type, list],
    );
    assert_list(&ctx, list_result, &[one, two]);

    let vector = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONCATENATE",
        &[vector_type, list],
    );
    assert!(matches!(
        ncl_object::classify_object(&ctx, vector),
        ObjectRef::SimpleVector(_)
    ));
    assert_eq!(ncl_object::simple_vector_length(&ctx, vector), Ok(2));
    assert_eq!(ncl_object::simple_vector_ref(&ctx, vector, 0), Ok(one));
    assert_eq!(ncl_object::simple_vector_ref(&ctx, vector, 1), Ok(two));

    let mut string = ncl_object::make_string(&mut ctx, &runtime, &['a', 'b'])
        .unwrap_or_else(|error| panic!("string: {error:?}"));
    let string_root = ncl_object::push_root(&mut ctx, &mut string);
    let concatenated = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONCATENATE",
        &[string_type, string],
    );
    assert!(matches!(
        ncl_object::classify_object(&ctx, concatenated),
        ObjectRef::String(_)
    ));
    assert_eq!(ncl_object::string_length(&ctx, concatenated), Ok(2));
    assert_eq!(ncl_object::string_ref(&ctx, concatenated, 0), Ok('a'));
    assert_eq!(ncl_object::string_ref(&ctx, concatenated, 1), Ok('b'));

    let dotted = call(&runtime, &mut ctx, &functions, "CONS", &[one, two]);
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "CONCATENATE",
            &[list_type, dotted],
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "CONCATENATE",
            &[Word::fixnum(1)],
        ),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "CONCATENATE",
            &[unknown_type],
        ),
        Err(ObjectError::TypeError)
    );

    assert!(ncl_object::pop_root(&mut ctx, string_root));
    assert!(ncl_object::pop_root(&mut ctx, list_root));
}

#[test]
fn getf_rejects_both_kinds_of_improper_property_list() {
    let (runtime, mut ctx, functions) = setup();
    let indicator = keyword(&mut ctx, &runtime, "GETF-TEST-INDICATOR");
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "GETF",
            &[Word::fixnum(1), indicator],
        ),
        Err(ObjectError::TypeError)
    );

    let malformed_pair = call(
        &runtime,
        &mut ctx,
        &functions,
        "CONS",
        &[indicator, Word::fixnum(2)],
    );
    assert_eq!(
        call_result(
            &runtime,
            &mut ctx,
            &functions,
            "GETF",
            &[malformed_pair, indicator],
        ),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn search_and_mismatch_reject_non_sequence_arguments() {
    let (runtime, mut ctx, functions) = setup();
    for (name, args) in [
        ("SEARCH", [Word::TRUE, Word::NIL]),
        ("SEARCH", [Word::NIL, Word::TRUE]),
        ("MISMATCH", [Word::TRUE, Word::NIL]),
        ("MISMATCH", [Word::NIL, Word::TRUE]),
    ] {
        assert_eq!(
            call_result(&runtime, &mut ctx, &functions, name, &args),
            Err(ObjectError::TypeError),
            "{name} should reject a non-sequence argument"
        );
    }
}

#[test]
fn subseq_defaults_end_and_rejects_out_of_range_bounds() {
    let (runtime, mut ctx, functions) = setup();
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);
    let three = Word::fixnum(3);
    let mut list = call(&runtime, &mut ctx, &functions, "LIST", &[one, two, three]);
    let list_root = ncl_object::push_root(&mut ctx, &mut list);

    let suffix = call(
        &runtime,
        &mut ctx,
        &functions,
        "SUBSEQ",
        &[list, Word::fixnum(1)],
    );
    assert_list(&ctx, suffix, &[two, three]);
    for (start, end) in [
        (Word::fixnum(2), Word::fixnum(1)),
        (Word::fixnum(0), Word::fixnum(4)),
    ] {
        assert_eq!(
            call_result(
                &runtime,
                &mut ctx,
                &functions,
                "SUBSEQ",
                &[list, start, end],
            ),
            Err(ObjectError::TypeError)
        );
    }

    assert!(ncl_object::pop_root(&mut ctx, list_root));
}
