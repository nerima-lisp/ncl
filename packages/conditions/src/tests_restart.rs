#![expect(
    clippy::unwrap_used,
    reason = "the test asserts restart lookups in a runtime it has just built"
)]

use ncl_object::{Runtime, ThreadContext, Word, make_cons, make_string, simple_vector_set};

use super::{find_restart_for, push_restart};

#[test]
fn a_restart_is_hidden_only_from_conditions_it_is_not_associated_with() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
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
    simple_vector_set(
        &mut ctx,
        record,
        crate::records::RESTART_CONDITIONS,
        associated,
    )
    .unwrap();

    assert_eq!(find_restart_for(&ctx, name, own), Ok(Some(record)));
    assert_eq!(find_restart_for(&ctx, name, other), Ok(None));
    assert_eq!(find_restart_for(&ctx, name, Word::NIL), Ok(Some(record)));
}
