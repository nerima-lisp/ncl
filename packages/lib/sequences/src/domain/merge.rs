//! `MERGE`.

use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

use super::order_sets::{call_predicate, key};
use super::selection::sequence_values;
use super::{list, list_from, sequence_argument};

/// Merge two sequences into a new sequence of `result_type`.
///
/// The merge is stable: an element of `second` precedes one of `first` only
/// when `predicate` holds for their keys in that order.
pub fn merge(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    [result_type, predicate, key_function]: [Word; 3],
    first: Word,
    second: Word,
) -> Result<Word, ObjectError> {
    let first = sequence_argument(ctx, first).and_then(|first| sequence_values(ctx, first))?;
    let second = sequence_argument(ctx, second).and_then(|second| sequence_values(ctx, second))?;
    let split = first.len();
    let total = split + second.len();
    let roots = [result_type, predicate, key_function]
        .into_iter()
        .chain(first)
        .chain(second)
        .collect::<Vec<_>>();
    ncl_object::with_rooted_slice(ctx, &roots, |ctx, roots| {
        let element =
            |roots: &[Word], index: usize| roots.get(index + 3).copied().ok_or(ObjectError::Layout);
        let mut order = Vec::with_capacity(total);
        let (mut left, mut right) = (0, split);
        while left < split && right < total {
            let [_, _, key_function, ..] = *roots else {
                return Err(ObjectError::Layout);
            };
            let item = element(roots, right)?;
            let mut right_key = key(ctx, runtime, key_function, item)?;
            let right_first = ncl_object::with_root(ctx, &mut right_key, |ctx, right_key| {
                let [_, _, key_function, ..] = *roots else {
                    return Err(ObjectError::Layout);
                };
                let item = element(roots, left)?;
                let left_key = key(ctx, runtime, key_function, item)?;
                let [_, predicate, ..] = *roots else {
                    return Err(ObjectError::Layout);
                };
                call_predicate(ctx, runtime, predicate, &[*right_key, left_key])
            })? != Word::NIL;
            let taken = if right_first { &mut right } else { &mut left };
            order.push(*taken);
            *taken += 1;
        }
        order.extend(left..split);
        order.extend(right..total);
        order
            .into_iter()
            .map(|index| element(roots, index))
            .collect::<Result<Vec<_>, _>>()
            .and_then(|merged| list_from(ctx, runtime, &merged))
            .and_then(|merged| {
                let result_type = roots.first().copied().ok_or(ObjectError::Layout)?;
                list::concatenate(ctx, runtime, &[result_type, merged])
            })
    })
}
