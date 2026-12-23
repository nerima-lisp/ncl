use super::{
    Options, SetKind, matches, options_from_roots, row_len, row_value, scoped_rows,
    sequence_values, set_operation, with_options, with_scope,
};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

pub fn union(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    set_operation(ctx, runtime, first, second, opts, SetKind::Union)
}

pub fn intersection(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    set_operation(ctx, runtime, first, second, opts, SetKind::Intersection)
}

pub fn set_difference(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    set_operation(ctx, runtime, first, second, opts, SetKind::Difference)
}

pub fn set_exclusive_or(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    set_operation(ctx, runtime, first, second, opts, SetKind::ExclusiveOr)
}

pub fn subsetp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    let rows = vec![sequence_values(ctx, first)?, sequence_values(ctx, second)?];
    scoped_rows(ctx, &rows, |ctx, row_roots, row_ranges| {
        with_options(ctx, opts, |ctx, option_roots| {
            for value_index in 0..row_len(row_ranges, 0)? {
                let mut found = false;
                for candidate_index in 0..row_len(row_ranges, 1)? {
                    let value = row_value(row_roots, row_ranges, 0, value_index)?;
                    let candidate = row_value(row_roots, row_ranges, 1, candidate_index)?;
                    if matches(
                        ctx,
                        runtime,
                        value,
                        candidate,
                        options_from_roots(option_roots),
                    )? {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return Ok(Word::NIL);
                }
            }
            Ok(Word::TRUE)
        })
    })
}

pub fn adjoin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    item: Word,
    list: Word,
    opts: Options,
) -> Result<Word, ObjectError> {
    if list != Word::NIL && !list.is_cons() {
        return Err(ObjectError::TypeError);
    }
    with_scope(ctx, &[item, list], |scope, handles| {
        let [item, list] = handles.as_slice() else {
            return Err(ObjectError::Layout);
        };
        let (item, list) = (*item, *list);
        let rows = vec![
            vec![scope.get(item).as_word()],
            sequence_values(scope.context(), scope.get(list).as_word())?,
        ];
        let found = scoped_rows(scope.context_mut(), &rows, |ctx, row_roots, row_ranges| {
            with_options(ctx, opts, |ctx, option_roots| {
                for index in 0..row_len(row_ranges, 1)? {
                    let item = row_value(row_roots, row_ranges, 0, 0)?;
                    let value = row_value(row_roots, row_ranges, 1, index)?;
                    if matches(ctx, runtime, item, value, options_from_roots(option_roots))? {
                        return Ok(true);
                    }
                }
                Ok(false)
            })
        })?;
        if found {
            return Ok(scope.get(list).as_word());
        }
        let cons = scope.make_cons(runtime, item, list)?;
        Ok(scope.get(cons).as_word())
    })
}
