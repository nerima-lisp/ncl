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
    use crate::tests_support::{Must, check, is_storage_error};

    #[test]
    fn tailp_propagates_unregistered_context_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut registered = ThreadContext::new();
        registered.register(&runtime).must("register");
        let list =
            super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let unregistered = ThreadContext::new();
        check(is_storage_error(&tailp(
            &unregistered,
            &runtime,
            Word::fixnum(42),
            list,
        )));
    }
}
