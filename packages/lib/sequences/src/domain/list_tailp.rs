use std::collections::HashSet;

use ncl_object::{LispError, Runtime, ThreadContext, Word, cdr};

pub fn tailp(
    ctx: &ThreadContext,
    _: &Runtime,
    object: Word,
    mut cursor: Word,
) -> Result<Word, LispError> {
    let mut visited = HashSet::new();
    while visited.insert(cursor) {
        if ncl_lib_numbers::eql_words(ctx, object, cursor) {
            return Ok(Word::TRUE);
        }
        if !cursor.is_cons() {
            return Ok(Word::NIL);
        }
        cursor = cdr(ctx, cursor)?;
    }
    Ok(Word::NIL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailp_propagates_unregistered_context_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let unregistered = ThreadContext::new();
        assert!(tailp(&unregistered, &runtime, Word::fixnum(42), list).is_err());
    }
}
