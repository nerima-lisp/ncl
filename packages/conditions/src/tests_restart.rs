#![expect(
    clippy::unwrap_used,
    reason = "the test asserts restart lookups in a runtime it has just built"
)]

use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_cons, make_string};

use super::{find_restart_for, is_restart, push_restart, register_class};
use crate::error::ConditionError;
use crate::records::RestartRecord;

#[test]
fn a_restart_is_hidden_only_from_conditions_it_is_not_associated_with() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    register_class(&runtime, &mut ctx).unwrap();
    let name = make_string(&mut ctx, &runtime, &['F']).unwrap();
    let record = push_restart(
        &mut ctx,
        &runtime,
        name,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap()
    .as_word();
    let own = Word::fixnum(1);
    let other = Word::fixnum(2);
    assert_eq!(find_restart_for(&ctx, name, other), Ok(Some(record)));

    let associated = make_cons(&mut ctx, &runtime, own, Word::NIL).unwrap();
    RestartRecord::from_word(record)
        .set_conditions(&mut ctx, associated)
        .unwrap();

    assert_eq!(find_restart_for(&ctx, name, own), Ok(Some(record)));
    assert_eq!(find_restart_for(&ctx, name, other), Ok(None));
    assert_eq!(find_restart_for(&ctx, name, Word::NIL), Ok(Some(record)));
}

#[test]
fn a_restart_needs_its_class_and_keeps_an_earlier_registration() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let push = |ctx: &mut ThreadContext| {
        push_restart(
            ctx,
            &runtime,
            Word::NIL,
            Word::NIL,
            Word::NIL,
            Word::NIL,
            Word::NIL,
        )
    };
    assert_eq!(
        push(&mut ctx),
        Err(ConditionError::Object(ObjectError::Layout))
    );

    runtime
        .define_class(&mut ctx, "RESTART", Word::fixnum(2))
        .unwrap();
    register_class(&runtime, &mut ctx).unwrap();
    assert_eq!(runtime.class(&mut ctx, "RESTART"), Some(Word::fixnum(2)));
    let restart = push(&mut ctx).unwrap().as_word();
    assert_eq!(is_restart(&mut ctx, &runtime, restart), Ok(true));
    assert_eq!(is_restart(&mut ctx, &runtime, Word::NIL), Ok(false));
}
