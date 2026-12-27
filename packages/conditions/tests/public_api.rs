#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! Boundaries of the Rust entry points that Lisp reaches only indirectly.

use ncl_conditions::{
    ConditionError, cerror, condition_class, make_condition, pop_cleanup, push_cleanup,
    push_handler, push_restart, restart_name, warn,
};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_string};

const fn failing_handler(
    _runtime: std::ptr::NonNull<()>,
    _ctx: &mut ThreadContext,
    _handler: Word,
    _arguments: &[Word],
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

#[test]
fn object_error_conversion_preserves_object_errors_and_maps_condition_failures() {
    assert_eq!(
        ncl_conditions::condition_object_error(ConditionError::Object(ObjectError::TypeError)),
        ObjectError::TypeError
    );
    for error in [
        ConditionError::Unhandled,
        ConditionError::NotACondition,
        ConditionError::RestartNotFound,
        ConditionError::ChainCorrupt,
    ] {
        assert_eq!(
            ncl_conditions::condition_object_error(error),
            ObjectError::Layout
        );
    }
}

#[test]
fn an_unhandled_warning_returns_and_a_handler_failure_propagates() {
    let (runtime, mut ctx) = setup();
    let class = condition_class(&mut ctx, &runtime, "SIMPLE-WARNING").unwrap();
    let condition = make_condition(&mut ctx, &runtime, class, &[]).unwrap();
    assert_eq!(warn(&mut ctx, condition), Ok(()));

    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_condition_handler_invoker(failing_handler);
    push_handler(&mut ctx, &runtime, class, Word::NIL).unwrap();
    assert_eq!(
        warn(&mut ctx, condition),
        Err(ConditionError::Object(ObjectError::TypeError))
    );
}

#[test]
fn cerror_rejects_a_value_that_is_not_a_condition() {
    let (runtime, mut ctx) = setup();
    assert_eq!(
        cerror(&mut ctx, &runtime, Word::NIL, Word::fixnum(1)),
        Err(ConditionError::Object(ObjectError::Layout))
    );
}

#[test]
fn a_restart_reports_the_name_it_was_pushed_with() {
    let (runtime, mut ctx) = setup();
    let name = make_string(&mut ctx, &runtime, &['R']).unwrap();
    let restart = push_restart(
        &mut ctx,
        &runtime,
        name,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let head = ctx.condition_handler_head();
    assert_eq!(head, restart.as_word());
    let read = restart_name(&ctx, head).unwrap();
    assert_eq!(ncl_object::string_ref(&ctx, read, 0), Ok('R'));
}

#[test]
fn popping_a_cleanup_restores_the_previous_chain() {
    let (runtime, mut ctx) = setup();
    let before = ctx.control_pointers();
    let record = push_cleanup(&mut ctx, &runtime, Word::NIL).unwrap();
    assert_ne!(ctx.control_pointers(), before);
    pop_cleanup(&mut ctx, record);
    let empty = usize::try_from(Word::NIL.bits()).unwrap();
    assert_eq!(ctx.control_pointers().1, Some(empty));
}
