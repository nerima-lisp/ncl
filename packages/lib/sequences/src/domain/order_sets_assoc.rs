use super::{Options, matches, with_scope};
use ncl_object::{HandleVec, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

fn matches_item<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    handles: &HandleVec<'scope>,
    value: Word,
) -> Result<bool, ObjectError> {
    let [item, _, key, test, test_not] = handles.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let key = scope.get(*key).as_word();
    let value = super::key(scope.context_mut(), runtime, key, value)?;
    let value = scope.root::<Word>(Local::from_word(value));
    let item = scope.get(*item).as_word();
    let value = scope.get(value).as_word();
    let opts = Options {
        key: Word::NIL,
        test: scope.get(*test).as_word(),
        test_not: scope.get(*test_not).as_word(),
    };
    matches(scope.context_mut(), runtime, item, value, opts)
}

fn assoc_like(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    item: Word,
    alist: Word,
    opts: Options,
    reverse: bool,
) -> Result<Word, ObjectError> {
    let root_values = [item, alist, opts.key, opts.test, opts.test_not];
    with_scope(ctx, &root_values, |scope, handles| {
        let cursor = scope.root(Local::from_word(
            scope
                .get(*handles.iter().nth(1).ok_or(ObjectError::Layout)?)
                .as_word(),
        ));
        while scope.get(cursor).as_word() != Word::NIL {
            if !scope.get(cursor).as_word().is_cons() {
                return Err(ObjectError::TypeError);
            }
            let pair = scope.root(Local::from_word(scope.car(cursor)?.as_word()));
            if scope.get(pair).as_word() != Word::NIL {
                if !scope.get(pair).as_word().is_cons() {
                    return Err(ObjectError::TypeError);
                }
                let value = if reverse {
                    scope.cdr(pair)?.as_word()
                } else {
                    scope.car(pair)?.as_word()
                };
                if matches_item(scope, runtime, handles, value)? {
                    return Ok(scope.get(pair).as_word());
                }
            }
            let next = scope.cdr(cursor)?.as_word();
            scope.set(cursor, Local::from_word(next));
        }
        Ok(Word::NIL)
    })
}

pub fn assoc(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    item: Word,
    alist: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    assoc_like(ctx, runtime, item, alist, opts, false)
}

pub fn rassoc(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    item: Word,
    alist: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    assoc_like(ctx, runtime, item, alist, opts, true)
}

pub fn member(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    item: Word,
    list: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    let root_values = [item, list, opts.key, opts.test, opts.test_not];
    with_scope(ctx, &root_values, |scope, handles| {
        let cursor = scope.root(Local::from_word(
            scope
                .get(*handles.iter().nth(1).ok_or(ObjectError::Layout)?)
                .as_word(),
        ));
        while scope.get(cursor).as_word() != Word::NIL {
            if !scope.get(cursor).as_word().is_cons() {
                return Err(ObjectError::TypeError);
            }
            let value = scope.car(cursor)?.as_word();
            if matches_item(scope, runtime, handles, value)? {
                return Ok(scope.get(cursor).as_word());
            }
            let next = scope.cdr(cursor)?.as_word();
            scope.set(cursor, Local::from_word(next));
        }
        Ok(Word::NIL)
    })
}
