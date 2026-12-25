//! Whitespace syntax queries on readtables.

use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_simple_vector};
use ncl_readtables::{Readtable, SYNTAX_WHITESPACE, has_whitespace_syntax, make_readtable};

#[test]
fn whitespace_syntax_comes_from_the_syntax_table() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let syntax = make_simple_vector(
        &mut ctx,
        &runtime,
        &[Word::fixnum(SYNTAX_WHITESPACE), Word::NIL],
    )?;
    let table = make_readtable(&mut ctx, &runtime, syntax, Word::NIL, Word::NIL)?;
    for (character, expected) in [('\0', true), ('\u{1}', false), ('a', false)] {
        assert_eq!(has_whitespace_syntax(&ctx, table, character), Ok(expected));
    }

    let malformed = make_readtable(&mut ctx, &runtime, Word::NIL, Word::NIL, Word::NIL)?;
    for object in [malformed, Readtable::from_word(Word::fixnum(1))] {
        assert_eq!(
            has_whitespace_syntax(&ctx, object, 'a'),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}
