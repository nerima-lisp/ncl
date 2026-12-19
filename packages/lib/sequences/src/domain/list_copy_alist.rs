use ncl_object::{LispError, List, Local, ObjectType, Runtime, Scope, ThreadContext, Word};

pub fn copy_alist(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: List,
) -> Result<Word, LispError> {
    let mut cursor = match list {
        List::Nil => Word::NIL,
        List::Cons(cons) => cons.into(),
    };
    let mut entries = Vec::new();
    while cursor.is_cons() {
        entries.push(ncl_object::car(ctx, cursor)?);
        cursor = ncl_object::cdr(ctx, cursor)?;
    }
    if cursor != Word::NIL {
        return Err(LispError::TypeError {
            datum: cursor,
            expected: ObjectType::Cons,
        });
    }

    let mut scope = Scope::new(ctx);
    let entries = entries
        .into_iter()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let entries = scope.root_many(&entries);
    let mut result = scope.root::<Word>(Local::from_word(Word::NIL));
    for entry in entries.iter().rev() {
        let word = scope.get(*entry).as_word();
        let copied = if word.is_cons() {
            let car = ncl_object::car(scope.context(), word)?;
            let cdr = ncl_object::cdr(scope.context(), word)?;
            let car = scope.root::<Word>(Local::from_word(car));
            let cdr = scope.root::<Word>(Local::from_word(cdr));
            scope.make_cons(runtime, car, cdr)?
        } else {
            *entry
        };
        result = scope.make_cons(runtime, copied, result)?;
    }
    Ok(scope.get(result).as_word())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ncl_object::{Cons, ObjectError};

    #[test]
    fn copy_alist_preserves_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let mut unregistered = ThreadContext::new();
        assert!(matches!(
            copy_alist(
                &mut unregistered,
                &runtime,
                List::Cons(Cons::from_word(list))
            ),
            Err(LispError::Object(ObjectError::Storage(_)))
        ));
    }
}
