#[path = "order_sets_assoc.rs"]
mod assoc;
pub use assoc::{assoc, member, rassoc};
#[path = "order_sets_extra.rs"]
mod extra;
use super::list_destructive_sets::SetKind;
pub use extra::{adjoin, intersection, set_difference, set_exclusive_or, subsetp, union};
use ncl_object::typed::FunctionDesignator;
use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, Handle, HandleVec, Local,
    MultipleValues, ObjectError, Runtime, Scope, Sequence, ThreadContext, Word,
};
use std::ops::Range;

pub(super) fn with_scope<'ctx, T>(
    ctx: &'ctx mut ThreadContext,
    values: &[Word],
    f: impl FnOnce(&mut Scope<'ctx>, &HandleVec<'ctx>) -> T,
) -> T {
    let mut scope = Scope::new(ctx);
    let locals = values
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let handles = scope.root_many(&locals);
    f(&mut scope, &handles)
}

fn word<'scope>(scope: &Scope<'scope>, handle: Handle<'scope>) -> Word {
    scope.get(handle).as_word()
}

pub(super) fn list_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    with_scope(ctx, values, |scope, handles| {
        let result = scope.root(Local::from_word(Word::NIL));
        for handle in handles.iter().rev() {
            let first = word(scope, *handle);
            let second = word(scope, result);
            let next = ncl_object::make_cons(scope.context_mut(), runtime, first, second)?;
            scope.set(result, Local::from_word(next));
        }
        Ok(word(scope, result))
    })
}
pub(super) fn scoped_rows<T>(
    ctx: &mut ThreadContext,
    words: &[Vec<Word>], // check-added-lines: allow(index) slice type
    f: impl FnOnce(&mut ThreadContext, &mut [Word], &[Range<usize>]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let values = words.iter().flatten().copied().collect::<Vec<_>>();
    let mut start = 0;
    let ranges = words
        .iter()
        .map(|row| {
            let range = start..start + row.len();
            start = range.end;
            range
        })
        .collect::<Vec<_>>();
    ncl_object::with_rooted_slice(ctx, &values, |ctx, roots| f(ctx, roots, &ranges))
}
#[derive(Clone, Copy)]
pub struct Options {
    pub key: Word,
    pub test: Word,
    pub test_not: Word,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            key: Word::NIL,
            test: Word::NIL,
            test_not: Word::NIL,
        }
    }
}
pub(super) fn with_options<T>(
    ctx: &mut ThreadContext,
    opts: Options,
    f: impl FnOnce(&mut ThreadContext, &mut [Word; 3]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let root_values = [opts.key, opts.test, opts.test_not];
    ncl_object::with_rooted_slice(ctx, &root_values, |ctx, roots| {
        let roots = roots.try_into().map_err(|_| ObjectError::Layout)?;
        f(ctx, roots)
    })
}
pub(super) const fn options_from_roots(roots: &[Word; 3]) -> Options {
    let [key, test, test_not] = *roots;
    Options {
        key,
        test,
        test_not,
    }
}
pub(super) fn row_len(ranges: &[Range<usize>], row: usize) -> Result<usize, ObjectError> {
    Ok(ranges.get(row).ok_or(ObjectError::Layout)?.len())
}
pub(super) fn row_value(
    roots: &[Word],
    ranges: &[Range<usize>],
    row: usize,
    index: usize,
) -> Result<Word, ObjectError> {
    let range = ranges.get(row).ok_or(ObjectError::Layout)?;
    let offset = range
        .start
        .checked_add(index)
        .filter(|offset| *offset < range.end)
        .ok_or(ObjectError::Layout)?;
    roots.get(offset).copied().ok_or(ObjectError::Layout)
}
pub(super) fn list_values(ctx: &mut ThreadContext, list: Word) -> Result<Vec<Word>, ObjectError> {
    super::list_argument(ctx, list)
        .and_then(|list| super::selection::sequence_values(ctx, Sequence::List(list)))
}
pub fn call_predicate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let mut values = Vec::with_capacity(args.len() + 1);
    values.push(function);
    values.extend_from_slice(args);
    with_scope(ctx, &values, |scope, handles| {
        let designator = FunctionDesignator::try_from_word(
            scope.context(),
            word(scope, *handles.iter().next().ok_or(ObjectError::Layout)?),
        )?;
        let mut caller = BuiltinFunctionCaller;
        let mut values = MultipleValues::new();
        let args = handles
            .iter()
            .skip(1)
            .map(|handle| word(scope, *handle))
            .collect::<Vec<_>>();
        caller.call_function(
            scope.context_mut(),
            runtime,
            designator,
            FunctionArguments::new(&args),
            &mut values,
        )
    })
}
pub fn key(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    key: Word,
    value: Word,
) -> Result<Word, ObjectError> {
    if key == Word::NIL {
        Ok(value)
    } else {
        call_predicate(ctx, runtime, key, &[value])
    }
}
pub(super) fn matches(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    a: Word,
    b: Word,
    opts: Options,
) -> Result<bool, ObjectError> {
    let root_values = [a, b, opts.key, opts.test, opts.test_not];
    with_scope(ctx, &root_values, |scope, handles| {
        let [first, second, key_handle, test, test_not] = handles.as_slice() else {
            return Err(ObjectError::Layout);
        };
        let key_fn = word(scope, *key_handle);
        let first = word(scope, *first);
        let keyed_a_word = key(scope.context_mut(), runtime, key_fn, first)?;
        let keyed_a = scope.root(Local::from_word(keyed_a_word));
        let key_fn = word(scope, *key_handle);
        let second = word(scope, *second);
        let keyed_second_word = key(scope.context_mut(), runtime, key_fn, second)?;
        let keyed_b = scope.root(Local::from_word(keyed_second_word));
        let left = word(scope, keyed_a);
        let right = word(scope, keyed_b);
        let test = word(scope, *test);
        let test_not = word(scope, *test_not);
        if test != Word::NIL {
            Ok(call_predicate(scope.context_mut(), runtime, test, &[left, right])? != Word::NIL)
        } else if test_not != Word::NIL {
            Ok(
                call_predicate(scope.context_mut(), runtime, test_not, &[left, right])?
                    == Word::NIL,
            )
        } else {
            Ok(ncl_lib_numbers::eql_words(scope.context(), left, right))
        }
    })
}
fn compare(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    a: Word,
    b: Word,
) -> Result<bool, ObjectError> {
    Ok(call_predicate(ctx, runtime, function, &[a, b])? != Word::NIL)
}
/// Reorder `sequence` in place so that `predicate` orders its keys.
///
/// The merge sort is stable and calls `predicate` `O(n log n)` times. It
/// permutes indices while the callbacks run, so an error or non-local exit from
/// `predicate` or `key_fn` leaves the sequence unchanged.
pub fn sort(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sequence: Word,
    predicate: Word,
    key_fn: Word,
) -> Result<Word, ObjectError> {
    let values = super::sequence_argument(ctx, sequence)
        .and_then(|sequence| super::selection::sequence_values(ctx, sequence))?;
    let mut roots = vec![sequence, predicate, key_fn];
    roots.extend_from_slice(&values);
    with_scope(ctx, &roots, |scope, handles| {
        let [sequence, predicate, key_h, value_handles @ ..] = handles.as_slice() else {
            return Err(ObjectError::Layout);
        };
        let (sequence_handle, predicate_handle, key_handle) = (*sequence, *predicate, *key_h);
        let key_values = scope.root_many(&vec![Local::from_word(Word::NIL); values.len()]);
        for (key_value_handle, value_handle) in key_values.iter().zip(value_handles.iter()) {
            let value = word(scope, *value_handle);
            let key_word = word(scope, key_handle);
            let keyed = if key_word == Word::NIL {
                value
            } else {
                key(scope.context_mut(), runtime, key_word, value)?
            };
            scope.set(*key_value_handle, Local::from_word(keyed));
        }
        let order = merge_sort(values.len(), |left, right| {
            let keys = key_values.as_slice();
            let left = word(scope, *keys.get(left).ok_or(ObjectError::Layout)?);
            let right = word(scope, *keys.get(right).ok_or(ObjectError::Layout)?);
            let predicate = word(scope, predicate_handle);
            compare(scope.context_mut(), runtime, predicate, left, right)
        })?;
        let sorted = order
            .into_iter()
            .map(|index| value_handles.get(index).copied().ok_or(ObjectError::Layout));
        let target = word(scope, sequence_handle);
        match super::sequence_value(scope.context(), target)? {
            // One pass over the conses: indexing a list from its head for every
            // element would be quadratic.
            Sequence::List(_) => {
                let mut cursor = target;
                for handle in sorted {
                    let value = word(scope, handle?);
                    ncl_object::rplaca(scope.context_mut(), cursor, value)?;
                    cursor = ncl_object::cdr(scope.context(), cursor)?;
                }
            }
            sequence => {
                for (i, handle) in sorted.enumerate() {
                    let value = word(scope, handle?);
                    super::filter::set_value(scope.context_mut(), sequence, i, value)?;
                }
            }
        }
        Ok(word(scope, sequence_handle))
    })
}

/// The indices `0..length` in the stable order that `precedes` defines, found
/// bottom up: every pass doubles the width of the sorted runs.
fn merge_sort(
    length: usize,
    mut precedes: impl FnMut(usize, usize) -> Result<bool, ObjectError>,
) -> Result<Vec<usize>, ObjectError> {
    let mut order = (0..length).collect::<Vec<_>>();
    let mut merged = Vec::with_capacity(length);
    let mut width = 1;
    while width < length {
        merged.clear();
        for pair in order.chunks(width.saturating_mul(2)) {
            let (mut left, mut right) = pair.split_at(width.min(pair.len()));
            while let (Some((&first, left_rest)), Some((&second, right_rest))) =
                (left.split_first(), right.split_first())
            {
                if precedes(second, first)? {
                    merged.push(second);
                    right = right_rest;
                } else {
                    merged.push(first);
                    left = left_rest;
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        std::mem::swap(&mut order, &mut merged);
        width = width.saturating_mul(2);
    }
    Ok(order)
}
pub(super) fn set_operation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    first: Word,
    second: Word,
    opts: Options,
    kind: SetKind,
) -> Result<Word, ObjectError> {
    let rows = vec![list_values(ctx, first)?, list_values(ctx, second)?];
    scoped_rows(ctx, &rows, |ctx, row_roots, row_ranges| {
        with_options(ctx, opts, |ctx, option_roots| {
            let sources: &[usize] = match kind {
                SetKind::Intersection | SetKind::Difference => &[0],
                SetKind::Union | SetKind::ExclusiveOr => &[0, 1],
            };
            let mut selected = Vec::new();
            for &row in sources {
                for index in 0..row_len(row_ranges, row)? {
                    let mut found = false;
                    if row == 1 || !matches!(kind, SetKind::Union) {
                        for other in 0..row_len(row_ranges, 1 - row)? {
                            let value = row_value(row_roots, row_ranges, row, index)?;
                            let candidate = row_value(row_roots, row_ranges, 1 - row, other)?;
                            let (left, right) = if row == 0 {
                                (value, candidate)
                            } else {
                                (candidate, value)
                            };
                            if matches(ctx, runtime, left, right, options_from_roots(option_roots))?
                            {
                                found = true;
                                break;
                            }
                        }
                    }
                    if found == matches!(kind, SetKind::Intersection) {
                        selected.push((row, index));
                    }
                }
            }
            let values = selected
                .into_iter()
                .map(|(row, index)| row_value(row_roots, row_ranges, row, index))
                .collect::<Result<Vec<_>, _>>()?;
            list_from(ctx, runtime, &values)
        })
    })
}
