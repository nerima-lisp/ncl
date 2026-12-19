use ncl_object::{LispError, List, Local, Runtime, Scope, ThreadContext, Word};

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
        items.push(ncl_object::car(ctx, cursor)?);
        cursor = ncl_object::cdr(ctx, cursor)?;
    }
    let tail = if ncl_lib_numbers::eql_words(ctx, cursor, object) {
        Word::NIL
    } else {
        cursor
    };
    if tail == Word::NIL {
        return super::list_from(ctx, runtime, &items).map_err(LispError::from);
    }
    let mut scope = Scope::new(ctx);
    let tail = scope.root::<Word>(Local::from_word(tail));
    super::list_from(scope.context_mut(), runtime, &items)
        .map_err(LispError::from)
        .and_then(|copy| {
            let tail = scope.get(tail).as_word();
            super::list::nconc(scope.context_mut(), runtime, &[copy, tail])
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ncl_object::{Cons, ObjectError};

    #[test]
    fn ldiff_preserves_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let mut unregistered = ThreadContext::new();
        assert!(matches!(
            ldiff(
                &mut unregistered,
                &runtime,
                List::Cons(Cons::from_word(list)),
                Word::NIL
            ),
            Err(LispError::Object(ObjectError::Storage(_)))
        ));
    }
}
