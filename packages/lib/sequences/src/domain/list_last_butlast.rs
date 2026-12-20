use ncl_object::{LispError, Runtime, ThreadContext, Word, car as object_car, cdr as object_cdr};

pub(super) fn last_cons(ctx: &ThreadContext, mut cursor: Word) -> Result<Option<Word>, LispError> {
    let mut last = None;
    while cursor.is_cons() {
        last = Some(cursor);
        cursor = object_cdr(ctx, cursor)?;
    }
    Ok(last)
}

/// Walks the list spine once, returning each cons with its car and the terminating atom.
fn spine(ctx: &ThreadContext, list: Word) -> Result<(Vec<(Word, Word)>, Word), LispError> {
    let mut cells = Vec::new();
    let mut cursor = list;
    while cursor.is_cons() {
        let (car, cdr) = object_car(ctx, cursor)
            .and_then(|car| object_cdr(ctx, cursor).map(|cdr| (car, cdr)))?;
        cells.push((cursor, car));
        cursor = cdr;
    }
    Ok((cells, cursor))
}

fn require_list(list: Word) -> Result<(), LispError> {
    if list != Word::NIL && !list.is_cons() {
        return Err(LispError::TypeError {
            datum: list,
            expected: ncl_object::ObjectType::Cons,
        });
    }
    Ok(())
}

pub fn last(ctx: &ThreadContext, list: Word, count: usize) -> Result<Word, LispError> {
    let (cells, end) = spine(ctx, list)?;
    if count == 0 {
        return Ok(end);
    }
    Ok(cells
        .len()
        .checked_sub(count)
        .and_then(|index| cells.get(index))
        .map_or(list, |&(cons, _)| cons))
}

pub fn butlast(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    list: Word,
    count: usize,
) -> Result<Word, LispError> {
    require_list(list)?;
    let (cells, end) = spine(ctx, list)?;
    let items = cells
        .iter()
        .take(cells.len().saturating_sub(count))
        .map(|&(_, car)| car)
        .collect::<Vec<_>>();
    let tail = if count == 0 { end } else { Word::NIL };
    super::super::list_from_with_tail(ctx, runtime, &items, tail).map_err(LispError::from)
}

pub fn nbutlast(ctx: &mut ThreadContext, list: Word, count: usize) -> Result<Word, LispError> {
    require_list(list)?;
    if count == 0 {
        return Ok(list);
    }
    let (cells, _) = spine(ctx, list)?;
    let Some(&(cons, _)) = cells
        .len()
        .checked_sub(count)
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| cells.get(index))
    else {
        return Ok(Word::NIL);
    };
    ncl_object::rplacd(ctx, cons, Word::NIL)
        .map(|_| list)
        .map_err(LispError::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_tail_operations_preserve_storage_errors() {
        let storage_errors = Runtime::new().ok().and_then(|runtime| {
            let mut registered = ThreadContext::new();
            registered
                .register(&runtime)
                .ok()
                .and_then(|()| {
                    ncl_object::make_cons(&mut registered, &runtime, Word::NIL, Word::NIL).ok()
                })
                .map(|list| {
                    let mut unregistered = ThreadContext::new();
                    [
                        format!("{:?}", nbutlast(&mut unregistered, list, 1)),
                        format!("{:?}", last(&unregistered, list, 1)),
                        format!("{:?}", butlast(&mut unregistered, &runtime, list, 1)),
                        format!(
                            "{:?}",
                            super::super::nconc(&mut unregistered, &runtime, &[list, Word::NIL])
                        ),
                    ]
                })
        });
        assert!(storage_errors.is_some_and(|errors| {
            errors
                .iter()
                .all(|error| error.starts_with("Err(Object(Storage("))
        }));
    }
}
