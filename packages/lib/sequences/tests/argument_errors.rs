//! Arguments the higher-order and duplicate operations reject.

#![expect(clippy::unwrap_used, reason = "tests assert on rejected arguments")]

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word};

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
    ncl_lib_sequences::register(&runtime).unwrap();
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
fn remove_duplicates_rejects_a_keyword_without_a_value() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_lib_sequences::register(&runtime).unwrap();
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
