//! Arguments the higher-order and duplicate operations reject.

#![expect(clippy::unwrap_used, reason = "tests assert on rejected arguments")]

use ncl_object::{FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_cons};

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    let function = FunctionObject::try_from(word).unwrap();
    runtime.call_builtin(ctx, function, args)
}

#[test]
fn mapping_operations_reject_a_value_that_names_no_function() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime, &mut ctx).unwrap();
    for name in [
        "EVERY", "SOME", "NOTANY", "NOTEVERY", "MAPCAR", "MAPC", "MAPCAN", "MAPLIST", "MAPL",
        "MAPCON",
    ] {
        assert!(
            call(&runtime, &mut ctx, name, &[Word::fixnum(5), Word::NIL]).is_err(),
            "{name}"
        );
    }
}

#[test]
fn mapping_operations_reject_a_dotted_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime, &mut ctx).unwrap();
    let reverse = runtime
        .function(&mut ctx, "COMMON-LISP", "REVERSE")
        .unwrap();
    let dotted = make_cons(&mut ctx, &runtime, Word::NIL, Word::fixnum(2)).unwrap();
    for name in ["EVERY", "SOME", "MAPCAR", "MAPL", "MAPCON"] {
        assert!(
            call(&runtime, &mut ctx, name, &[reverse, dotted]).is_err(),
            "{name}"
        );
    }
}

#[test]
fn mapcar_rejects_a_list_that_becomes_circular_after_any_prefix() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime, &mut ctx).unwrap();
    let reverse = runtime
        .function(&mut ctx, "COMMON-LISP", "REVERSE")
        .unwrap();
    for length in 1..=9 {
        let mut conses = Vec::new();
        let mut list = Word::NIL;
        for _ in 0..length {
            list = make_cons(&mut ctx, &runtime, Word::NIL, list).unwrap();
            conses.push(list);
        }
        let mapped = call(&runtime, &mut ctx, "MAPCAR", &[reverse, list]).unwrap();
        let count = call(&runtime, &mut ctx, "LIST-LENGTH", &[mapped]).unwrap();
        assert_eq!(count, Word::fixnum(length));
        for target in &conses {
            ncl_object::rplacd(&mut ctx, conses[0], *target).unwrap();
            assert_eq!(
                call(&runtime, &mut ctx, "MAPCAR", &[reverse, list]),
                Err(ObjectError::TypeError),
                "{length} conses"
            );
        }
    }
}

#[test]
fn remove_duplicates_rejects_a_start_that_is_not_an_index() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime, &mut ctx).unwrap();
    let keyword = runtime.ensure_package(&mut ctx, "KEYWORD").unwrap();
    let (start, _) = Package::from_word(keyword)
        .intern(&mut ctx, &runtime, "START")
        .unwrap();
    assert!(
        call(
            &runtime,
            &mut ctx,
            "REMOVE-DUPLICATES",
            &[Word::NIL, start, Word::TRUE]
        )
        .is_err()
    );
}

#[test]
fn remove_duplicates_rejects_a_keyword_without_a_value() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime, &mut ctx).unwrap();
    assert!(
        call(
            &runtime,
            &mut ctx,
            "REMOVE-DUPLICATES",
            &[Word::NIL, Word::fixnum(5)]
        )
        .is_err()
    );
}
