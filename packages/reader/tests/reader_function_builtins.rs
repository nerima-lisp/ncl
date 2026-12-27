//! Tests for the registered PARSE-INTEGER builtin.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin behavior.")]

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_string};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_reader::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function).unwrap(), args)
}

fn string(runtime: &Runtime, ctx: &mut ThreadContext, text: &str) -> Word {
    let characters = text.chars().collect::<Vec<_>>();
    make_string(ctx, runtime, &characters).unwrap()
}

#[test]
fn parse_integer_returns_the_integer() {
    let (runtime, mut ctx) = setup();

    let text = string(&runtime, &mut ctx, " -123 ");
    assert_eq!(
        call(&runtime, &mut ctx, "PARSE-INTEGER", &[text]),
        Ok(Word::fixnum(-123))
    );
}
