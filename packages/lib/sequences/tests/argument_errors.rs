//! Tests for the element comparison of the sequence builtins.

use ncl_object::{FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_sequences::register(&runtime)?;
    Ok((runtime, ctx))
}

fn builtin(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = FunctionObject::try_from(builtin(ctx, runtime, name)?)?;
    runtime.call_builtin_from_generated_code(ctx, function, args)
}

fn list(ctx: &mut ThreadContext, runtime: &Runtime, items: &[Word]) -> Result<Word, ObjectError> {
    call(ctx, runtime, "LIST", items)
}

#[test]
fn elements_are_compared_with_eql_by_default() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let element = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let element = HeapRootedWord::new(&ctx, element.into())?;
    let items = list(&mut ctx, &runtime, &[Word::fixnum(1), element.get()])?;
    let items = HeapRootedWord::new(&ctx, items)?;
    let probe = ncl_object::make_double(&mut ctx, &runtime, 2.5)?;
    let probe = HeapRootedWord::new(&ctx, probe.into())?;
    let pattern = list(&mut ctx, &runtime, &[probe.get()])?;
    let pattern = HeapRootedWord::new(&ctx, pattern)?;
    assert_ne!(probe.get(), element.get());
    for (name, first, expected) in [
        ("COUNT", &probe, 1),
        ("POSITION", &probe, 1),
        ("SEARCH", &pattern, 1),
    ] {
        assert_eq!(
            call(&mut ctx, &runtime, name, &[first.get(), items.get()])?,
            Word::fixnum(expected),
            "{name}"
        );
    }
    let rest = call(&mut ctx, &runtime, "REMOVE", &[probe.get(), items.get()])?;
    assert_eq!(
        call(&mut ctx, &runtime, "LENGTH", &[rest])?,
        Word::fixnum(1)
    );
    Ok(())
}
