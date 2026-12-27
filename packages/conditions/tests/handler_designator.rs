#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! `NCL-EXT::PUSH-HANDLER` and `PUSH-HANDLER-GROUP` accept only function
//! designators.

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_cons};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn builtin(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    runtime
        .function(ctx, "NCL-EXT", name)
        .and_then(|word| FunctionObject::try_from(word).ok())
        .unwrap()
}

fn class_name(runtime: &Runtime, ctx: &mut ThreadContext) -> Word {
    let package = runtime.ensure_package(ctx, "COMMON-LISP").unwrap();
    ncl_object::Package::from_word(package)
        .intern(ctx, runtime, "ERROR")
        .unwrap()
        .0
}

#[test]
fn a_handler_that_is_not_a_function_designator_is_a_type_error() {
    let (runtime, mut ctx) = setup();
    let push = builtin(&runtime, &mut ctx, "PUSH-HANDLER");
    let class = class_name(&runtime, &mut ctx);
    let head = ctx.condition_handler_head();

    assert_eq!(
        runtime.call_builtin(&mut ctx, push, &[class, Word::fixnum(5)]),
        Err(ObjectError::TypeError)
    );
    assert!(ctx.take_pending_condition().is_some());
    assert_eq!(ctx.condition_handler_head(), head);
}

#[test]
fn a_symbol_handler_is_accepted_when_it_is_pushed() {
    let (runtime, mut ctx) = setup();
    let push = builtin(&runtime, &mut ctx, "PUSH-HANDLER");
    let class = class_name(&runtime, &mut ctx);
    let head = ctx.condition_handler_head();

    // NIL is a symbol; calling it is what fails.
    for handler in [Word::NIL, class] {
        runtime
            .call_builtin(&mut ctx, push, &[class, handler])
            .unwrap();
    }
    assert_ne!(ctx.condition_handler_head(), head);
}

#[test]
fn a_group_with_one_bad_handler_pushes_nothing() {
    let (runtime, mut ctx) = setup();
    let push = builtin(&runtime, &mut ctx, "PUSH-HANDLER-GROUP");
    let class = class_name(&runtime, &mut ctx);
    let classes = make_cons(&mut ctx, &runtime, class, Word::NIL).unwrap();
    let classes = make_cons(&mut ctx, &runtime, class, classes).unwrap();
    let handlers = make_cons(&mut ctx, &runtime, Word::fixnum(5), Word::NIL).unwrap();
    let handlers = make_cons(&mut ctx, &runtime, class, handlers).unwrap();
    let head = ctx.condition_handler_head();

    assert_eq!(
        runtime.call_builtin(&mut ctx, push, &[classes, handlers]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(ctx.condition_handler_head(), head);
}
