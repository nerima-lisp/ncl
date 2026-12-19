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
