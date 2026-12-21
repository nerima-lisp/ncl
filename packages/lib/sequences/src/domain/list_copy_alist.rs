use crate::domain::cell;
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
        let (entry, next) = cell(ctx, cursor)?;
        entries.push(entry);
        cursor = next;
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
            cell(scope.context(), word).and_then(|(car, cdr)| {
                let car = scope.root::<Word>(Local::from_word(car));
                let cdr = scope.root::<Word>(Local::from_word(cdr));
                scope.make_cons(runtime, car, cdr)
            })
        } else {
            Ok(*entry)
        };
        result = copied.and_then(|copied| scope.make_cons(runtime, copied, result))?;
    }
    Ok(scope.get(result).as_word())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, is_storage_error};
    use ncl_object::Cons;

    #[test]
    fn copy_alist_preserves_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut registered = ThreadContext::new();
        registered.register(&runtime).must("register");
        let list =
            super::super::list::cons(&mut registered, &runtime, Word::NIL, Word::NIL).must("cons");
        let mut unregistered = ThreadContext::new();
        check(is_storage_error(&copy_alist(
            &mut unregistered,
            &runtime,
            List::Cons(Cons::from_word(list)),
        )));
    }
}
