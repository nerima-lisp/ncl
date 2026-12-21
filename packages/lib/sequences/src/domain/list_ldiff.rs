use crate::domain::cell;
use ncl_object::{LispError, List, Runtime, ThreadContext, Word};

pub fn ldiff(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: List,
    object: Word,
) -> Result<Word, LispError> {
    let mut cursor = match list {
        List::Nil => Word::NIL,
        List::Cons(cons) => cons.into(),
    };
    let mut items = Vec::new();
    while cursor.is_cons() && !ncl_lib_numbers::eql_words(ctx, cursor, object) {
        let (item, next) = cell(ctx, cursor)?;
        items.push(item);
        cursor = next;
    }
    let tail = if ncl_lib_numbers::eql_words(ctx, cursor, object) {
        Word::NIL
    } else {
        cursor
    };
    super::list_from_with_tail(ctx, runtime, &items, tail).map_err(LispError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, is_storage_error};
    use ncl_object::Cons;

    #[test]
    fn ldiff_preserves_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut registered = ThreadContext::new();
        registered.register(&runtime).must("register");
        let list =
            super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        check(is_storage_error(&ldiff(
            &mut unregistered,
            &runtime,
            List::Cons(Cons::from_word(list)),
            Word::NIL,
        )));
    }
}
