use ncl_object::{
    LispError, Local, Runtime, Scope, ThreadContext, Word, car as object_car, cdr as object_cdr,
};

pub(super) fn last_cons(ctx: &ThreadContext, mut cursor: Word) -> Result<Option<Word>, LispError> {
    let mut last = None;
    while cursor.is_cons() {
        last = Some(cursor);
        cursor = object_cdr(ctx, cursor)?;
    }
    Ok(last)
}

pub fn last(ctx: &ThreadContext, list: Word, count: usize) -> Result<Word, LispError> {
    let mut lead = list;
    for _ in 0..count {
        if !lead.is_cons() {
            return Ok(list);
        }
        lead = object_cdr(ctx, lead)?;
    }
    let mut result = list;
    while lead.is_cons() {
        lead = object_cdr(ctx, lead)?;
        result = object_cdr(ctx, result)?;
    }
    Ok(result)
}

pub fn butlast(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: Word,
    count: usize,
) -> Result<Word, LispError> {
    if list != Word::NIL && !list.is_cons() {
        return Err(LispError::TypeError {
            datum: list,
            expected: ncl_object::ObjectType::Cons,
        });
    }
    let mut suffix = list;
    for _ in 0..count {
        if !suffix.is_cons() {
            return Ok(Word::NIL);
        }
        suffix = object_cdr(ctx, suffix)?;
    }
    let mut end = list;
    while suffix.is_cons() {
        suffix = object_cdr(ctx, suffix)?;
        end = object_cdr(ctx, end)?;
    }

    let mut items = Vec::new();
    let mut cursor = list;
    while cursor != end {
        items.push(object_car(ctx, cursor)?);
        cursor = object_cdr(ctx, cursor)?;
    }
    if count == 0 && suffix != Word::NIL {
        let mut scope = Scope::new(ctx);
        let tail = scope.root::<Word>(Local::from_word(suffix));
        return super::super::list_from(scope.context_mut(), runtime, &items)
            .map_err(LispError::from)
            .and_then(|copy| {
                let tail = scope.get(tail).as_word();
                super::nconc(scope.context_mut(), runtime, &[copy, tail])
            });
    }
    super::super::list_from(ctx, runtime, &items).map_err(LispError::from)
}

pub fn nbutlast(ctx: &mut ThreadContext, list: Word, count: usize) -> Result<Word, LispError> {
    if list != Word::NIL && !list.is_cons() {
        return Err(LispError::TypeError {
            datum: list,
            expected: ncl_object::ObjectType::Cons,
        });
    }
    if count == 0 {
        return Ok(list);
    }
    let suffix = last(ctx, list, count)?;
    if suffix == list {
        return Ok(Word::NIL);
    }
    let mut cursor = list;
    loop {
        let next = object_cdr(ctx, cursor)?;
        if next == suffix {
            ncl_object::rplacd(ctx, cursor, Word::NIL)?;
            return Ok(list);
        }
        cursor = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ncl_object::ObjectError;

    #[test]
    fn nbutlast_preserves_storage_errors() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut registered = ThreadContext::new();
        registered
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let list = ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL)
            .unwrap_or_else(|error| panic!("cons: {error:?}"));
        let mut unregistered = ThreadContext::new();
        assert!(matches!(
            nbutlast(&mut unregistered, list, 1),
            Err(LispError::Object(ObjectError::Storage(_)))
        ));
    }
}
