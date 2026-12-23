use ncl_object::{Runtime, ThreadContext, Word, make_cons, make_string, simple_vector_set};

use super::{find_restart_for, push_restart};
use crate::ConditionError;

#[test]
fn a_restart_is_hidden_only_from_conditions_it_is_not_associated_with()
-> Result<(), ConditionError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = make_string(&mut ctx, &runtime, &['F'])?;
    let record = push_restart(
        &mut ctx,
        &runtime,
        name,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?
    .as_word();
    let own = Word::fixnum(1);
    let other = Word::fixnum(2);
    assert_eq!(find_restart_for(&ctx, name, other)?, Some(record));

    let associated = make_cons(&mut ctx, &runtime, own, Word::NIL)?;
    simple_vector_set(
        &mut ctx,
        record,
        crate::records::RESTART_CONDITIONS,
        associated,
    )?;

    assert_eq!(find_restart_for(&ctx, name, own)?, Some(record));
    assert_eq!(find_restart_for(&ctx, name, other)?, None);
    assert_eq!(find_restart_for(&ctx, name, Word::NIL)?, Some(record));
    Ok(())
}
