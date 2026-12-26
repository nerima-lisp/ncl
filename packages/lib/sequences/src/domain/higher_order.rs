//! Higher-order sequence operations.

use ncl_object::{
    FunctionArguments, FunctionCaller, FunctionDesignator, List, MultipleValues, ObjectError,
    Runtime, Sequence, ThreadContext, Word, simple_vector_length, simple_vector_ref,
};

use super::result_type::ResultType;

fn scope_roots<T>(
    ctx: &mut ThreadContext,
    values: &[Word],
    f: impl FnOnce(&mut ThreadContext, &mut [Word]) -> Result<T, ObjectError>, // check-added-lines: allow(index) slice type
) -> Result<T, ObjectError> {
    ncl_object::with_rooted_slice(ctx, values, f)
}

fn scope_rooted_slice<T>(
    ctx: &mut ThreadContext,
    values: &[Word],
    f: impl FnOnce(&mut ThreadContext, &mut [Word]) -> Result<T, ObjectError>, // check-added-lines: allow(index) slice type
) -> Result<T, ObjectError> {
    ncl_object::with_rooted_slice(ctx, values, f)
}

fn fixed_roots<const N: usize, T>(
    ctx: &mut ThreadContext,
    values: &[Word; N],
    f: impl FnOnce(&mut ThreadContext, &mut [Word; N]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    scope_roots(ctx, values, |ctx, roots| {
        let roots = roots.try_into().map_err(|_| ObjectError::Layout)?;
        f(ctx, roots)
    })
}

use core::ops::Range;

fn list_word(list: List) -> Word {
    match list {
        List::Nil => Word::NIL,
        List::Cons(cons) => cons.into(),
    }
}

fn values(ctx: &ThreadContext, sequence: Sequence) -> Result<Vec<Word>, ObjectError> {
    match sequence {
        Sequence::List(list) => {
            let mut result = Vec::new();
            let mut cursor = list_word(list);
            // A circular list comes back to `checkpoint`, which moves to the
            // current cons each time the number of elements doubles.
            let mut checkpoint = cursor;
            let mut next_checkpoint = 1;
            while cursor != Word::NIL {
                if !cursor.is_cons() {
                    return Err(ObjectError::TypeError);
                }
                result.push(ncl_object::car(ctx, cursor)?);
                cursor = ncl_object::cdr(ctx, cursor)?;
                if cursor == checkpoint {
                    return Err(ObjectError::TypeError);
                }
                if result.len() == next_checkpoint {
                    checkpoint = cursor;
                    next_checkpoint *= 2;
                }
            }
            Ok(result)
        }
        Sequence::Vector(vector) => {
            let word: Word = vector.into();
            (0..simple_vector_length(ctx, word)?)
                .map(|index| simple_vector_ref(ctx, word, index))
                .collect()
        }
        Sequence::String(string) => {
            let word: Word = string.into();
            (0..ncl_object::string_length(ctx, word)?)
                .map(|index| {
                    ncl_object::string_ref(ctx, word, index)
                        .map(|character| Word::character(u32::from(character)))
                })
                .collect()
        }
        Sequence::Array { object, .. } => super::array_values(ctx, object),
    }
}

fn list_values(ctx: &mut ThreadContext, list: Word) -> Result<Vec<Word>, ObjectError> {
    super::list_argument(ctx, list).and_then(|list| values(ctx, Sequence::List(list)))
}

struct RootedNested<'a> {
    values: &'a mut [Word], // check-added-lines: allow(index) slice type
    ranges: Vec<Range<usize>>,
}

impl RootedNested<'_> {
    fn iter(&self) -> impl Iterator<Item = &[Word]> {
        self.ranges.iter().map(|range| &self.values[range.clone()]) // check-added-lines: allow(index) slice type
    }
}

fn rooted_nested<T>(
    ctx: &mut ThreadContext,
    words: &[Vec<Word>], // check-added-lines: allow(index) slice type
    f: impl FnOnce(&mut ThreadContext, RootedNested<'_>) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let mut flat = Vec::new();
    let mut ranges = Vec::with_capacity(words.len());
    for row in words {
        let start = flat.len();
        flat.extend(row);
        ranges.push(start..flat.len());
    }
    scope_rooted_slice(ctx, &flat, |ctx, rooted| {
        f(
            ctx,
            RootedNested {
                values: rooted,
                ranges,
            },
        )
    })
}

fn call<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    callback: FunctionDesignator,
    args: &[Word],
) -> Result<(Word, MultipleValues), ObjectError> {
    let mut values = MultipleValues::new();
    let result = caller.call_function(
        ctx,
        runtime,
        callback,
        FunctionArguments::new(args),
        &mut values,
    )?;
    Ok((result, values))
}

fn callback(ctx: &ThreadContext, word: Word) -> Result<FunctionDesignator, ObjectError> {
    FunctionDesignator::try_from_word(ctx, word)
}

/// MAP over the sequences, discarding the results when `result_type` is `None`.
pub fn map<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    result_type: Option<ResultType>,
    function: Word,
    sequences: &[Sequence],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let callback_word = function;
    let callback_roots = [callback_word];
    fixed_roots(ctx, &callback_roots, |ctx, rooted_callback| {
        let [function] = *rooted_callback;
        callback(ctx, function)?;
        let sources = sequences
            .iter()
            .map(|sequence| values(ctx, *sequence))
            .collect::<Result<Vec<_>, _>>()?;
        let length = sources.iter().map(Vec::len).min().unwrap_or(0);
        rooted_nested(ctx, &sources, |ctx, sources| {
            let result = vec![Word::NIL; length];
            scope_rooted_slice(ctx, &result, |ctx, rooted_result| {
                for (index, value) in rooted_result.iter_mut().enumerate() {
                    let args = sources
                        .iter()
                        .map(|source| source.get(index).copied().ok_or(ObjectError::Layout))
                        .collect::<Result<Vec<_>, _>>()?;
                    let [function] = *rooted_callback;
                    let callback = callback(ctx, function)?;
                    *value = call(ctx, runtime, caller, callback, &args)?.0;
                }
                result_type.map_or(Ok(Word::NIL), |result_type| {
                    result_type.build(ctx, runtime, rooted_result)
                })
            })
        })
    })
}

/// MAP-INTO the destination, returning it.
///
/// A destination's fill pointer does not limit the number of iterations and is
/// set to that number afterwards.
pub fn map_into<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    destination: Word,
    function: Word,
    sequences: &[Sequence],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let roots = [destination, function];
    fixed_roots(ctx, &roots, |ctx, roots| {
        let [destination, _] = *roots;
        let destination_sequence = super::sequence_argument(ctx, destination)?;
        let capacity = match destination_sequence {
            Sequence::Array { object, .. } => super::array_capacity(ctx, object)?,
            Sequence::List(_) | Sequence::Vector(_) | Sequence::String(_) => {
                values(ctx, destination_sequence)?.len()
            }
        };
        let sources = sequences
            .iter()
            .map(|sequence| values(ctx, *sequence))
            .collect::<Result<Vec<_>, _>>()?;
        let length = std::iter::once(capacity)
            .chain(sources.iter().map(Vec::len))
            .min()
            .unwrap_or(0);
        rooted_nested(ctx, &sources, |ctx, sources| {
            let results = vec![Word::NIL; length];
            scope_rooted_slice(ctx, &results, |ctx, results| {
                for (index, result) in results.iter_mut().enumerate() {
                    let args = sources
                        .iter()
                        .map(|source| source.get(index).copied().ok_or(ObjectError::Layout))
                        .collect::<Result<Vec<_>, _>>()?;
                    let [_, function] = *roots;
                    *result = call(ctx, runtime, caller, callback(ctx, function)?, &args)?.0;
                }
                let [destination, _] = *roots;
                let destination_sequence = super::sequence_value(ctx, destination)?;
                if let Sequence::List(list) = destination_sequence {
                    let mut cursor = list_word(list);
                    for value in results.iter().copied() {
                        ncl_object::rplaca(ctx, cursor, value)?;
                        cursor = ncl_object::cdr(ctx, cursor)?;
                    }
                } else {
                    for (index, value) in results.iter().copied().enumerate() {
                        super::filter::set_value(ctx, destination_sequence, index, value)?;
                    }
                }
                if let Sequence::Array { object, .. } = destination_sequence
                    && super::has_fill_pointer(ctx, object)?
                {
                    ncl_arrays::set_fill_pointer(ctx, object, length)?;
                }
                let [destination, _] = *roots;
                Ok(destination)
            })
        })
    })
}

#[path = "higher_order_reduce.rs"]
mod higher_order_reduce;
pub use higher_order_reduce::{ReduceOptions, reduce};

/// EVERY, SOME, NOTANY, and NOTEVERY. The operation is selected by `kind`.
pub fn predicate<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    kind: Predicate,
    function: Word,
    sequences: &[Sequence],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    if sequences.is_empty() {
        return Err(ObjectError::TypeError);
    }
    let callback_root = [function];
    fixed_roots(ctx, &callback_root, |ctx, root| {
        let [function] = *root;
        callback(ctx, function)?;
        let source_values = sequences
            .iter()
            .map(|sequence| values(ctx, *sequence))
            .collect::<Result<Vec<_>, _>>()?;
        rooted_nested(ctx, &source_values, |ctx, source_values| {
            let length = source_values.iter().map(<[Word]>::len).min().unwrap_or(0);
            let mut result = matches!(kind, Predicate::Every | Predicate::NotAny);
            let mut some_result = Word::NIL;
            for index in 0..length {
                let args = source_values
                    .iter()
                    .map(|source| source.get(index).copied().ok_or(ObjectError::Layout))
                    .collect::<Result<Vec<_>, _>>()?;
                let [function] = *root;
                let callback = callback(ctx, function)?;
                let predicate_result = call(ctx, runtime, caller, callback, &args)?.0;
                let truth = predicate_result != Word::NIL;
                result = match kind {
                    Predicate::Every | Predicate::Some => truth,
                    Predicate::NotAny | Predicate::NotEvery => !truth,
                };
                if matches!(kind, Predicate::Every | Predicate::NotEvery) && !truth
                    || matches!(kind, Predicate::Some | Predicate::NotAny) && truth
                {
                    if kind == Predicate::Some {
                        some_result = predicate_result;
                    }
                    break;
                }
            }
            Ok(if kind == Predicate::Some {
                some_result
            } else if result {
                Word::TRUE
            } else {
                Word::NIL
            })
        })
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Predicate {
    Every,
    Some,
    NotAny,
    NotEvery,
}

fn list_map<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
    tails: bool,
) -> Result<Vec<Word>, ObjectError> {
    if lists.is_empty() {
        return Err(ObjectError::TypeError);
    }
    let list_roots = lists.to_vec();
    scope_roots(ctx, &list_roots, |ctx, lists| {
        let function_root = [function];
        fixed_roots(ctx, &function_root, |ctx, function_root| {
            let sources = lists
                .iter()
                .map(|list| list_values(ctx, *list))
                .collect::<Result<Vec<_>, _>>()?;
            let length = sources.iter().map(Vec::len).min().unwrap_or(0);
            rooted_nested(ctx, &sources, |ctx, sources| {
                let result = vec![Word::NIL; length];
                scope_rooted_slice(ctx, &result, |ctx, rooted_result| {
                    let [function] = *function_root;
                    callback(ctx, function)?;
                    for (index, value) in rooted_result.iter_mut().enumerate() {
                        let args = if tails {
                            lists
                                .iter()
                                .map(|list| nth_tail(ctx, *list, index))
                                .collect::<Result<Vec<_>, _>>()?
                        } else {
                            sources
                                .iter()
                                .map(|source| source.get(index).copied().ok_or(ObjectError::Layout))
                                .collect::<Result<Vec<_>, _>>()?
                        };
                        let [function] = *function_root;
                        let callback = callback(ctx, function)?;
                        *value = call(ctx, runtime, caller, callback, &args)?.0;
                    }
                    Ok(rooted_result.to_vec())
                })
            })
        })
    })
}

fn nth_tail(ctx: &ThreadContext, mut list: Word, index: usize) -> Result<Word, ObjectError> {
    for _ in 0..index {
        list = ncl_object::cdr(ctx, list)?;
    }
    Ok(list)
}

pub fn mapcar<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let result = list_map(ctx, runtime, function, lists, caller, false)?;
    super::list_from(ctx, runtime, &result)
}

pub fn mapc<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let list_roots = lists.to_vec();
    scope_roots(ctx, &list_roots, |ctx, rooted_lists| {
        list_map(ctx, runtime, function, lists, caller, false)?;
        Ok(*rooted_lists.first().ok_or(ObjectError::TypeError)?)
    })
}

pub fn maplist<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let result = list_map(ctx, runtime, function, lists, caller, true)?;
    scope_rooted_slice(ctx, &result, |ctx, rooted_result| {
        super::list_from(ctx, runtime, rooted_result)
    })
}

pub fn mapl<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let list_roots = lists.to_vec();
    scope_roots(ctx, &list_roots, |ctx, rooted_lists| {
        list_map(ctx, runtime, function, lists, caller, true)?;
        Ok(*rooted_lists.first().ok_or(ObjectError::TypeError)?)
    })
}

pub fn mapcan<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let results = list_map(ctx, runtime, function, lists, caller, false)?;
    flatten_results(ctx, runtime, &results)
}

pub fn mapcon<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    lists: &[Word],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let results = list_map(ctx, runtime, function, lists, caller, true)?;
    flatten_results(ctx, runtime, &results)
}

fn flatten_results(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    results: &[Word],
) -> Result<Word, ObjectError> {
    scope_rooted_slice(ctx, results, |ctx, rooted_results| {
        super::list::nconc(ctx, runtime, rooted_results).map_err(|error| {
            ctx.set_pending_lisp_error(error);
            ObjectError::TypeError
        })
    })
}
