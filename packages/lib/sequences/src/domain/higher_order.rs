//! Higher-order sequence operations.

use ncl_object::{
    FunctionArguments, FunctionCaller, FunctionDesignator, List, MultipleValues, ObjectError,
    Runtime, Sequence, ThreadContext, Word, make_simple_vector, simple_vector_length,
    simple_vector_ref,
};
use std::collections::HashSet;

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
            let mut seen = HashSet::new();
            let mut cursor = list_word(list);
            while cursor != Word::NIL {
                if !cursor.is_cons() || !seen.insert(cursor) {
                    return Err(ObjectError::TypeError);
                }
                result.push(ncl_object::car(ctx, cursor)?);
                cursor = ncl_object::cdr(ctx, cursor)?;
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
        Sequence::BitVector(word) => super::bit_values(ctx, word),
    }
}

fn list_values(ctx: &ThreadContext, sequence: Sequence) -> Result<Vec<Word>, ObjectError> {
    if !matches!(sequence, Sequence::List(_)) {
        return Err(ObjectError::TypeError);
    }
    values(ctx, sequence)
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

#[derive(Clone, Copy)]
enum ResultKind {
    List,
    Vector,
    String,
    BitVector,
}

fn sequence_result(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    result_type: ResultKind,
    values: &[Word],
) -> Result<Word, ObjectError> {
    scope_rooted_slice(ctx, values, |ctx, rooted_values| match result_type {
        ResultKind::List => super::list_from(ctx, runtime, rooted_values),
        ResultKind::Vector => make_simple_vector(ctx, runtime, rooted_values),
        ResultKind::String => super::make_text(ctx, runtime, rooted_values),
        ResultKind::BitVector => super::make_bits(ctx, runtime, rooted_values),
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

/// MAP over zero or more list/vector/string sequences.
pub fn map<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    result_type: Sequence,
    function: Word,
    sequences: &[Sequence],
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let result_type = match result_type {
        Sequence::List(_) => ResultKind::List,
        Sequence::Vector(_) => ResultKind::Vector,
        Sequence::String(_) => ResultKind::String,
        Sequence::BitVector(_) => ResultKind::BitVector,
    };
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
                sequence_result(ctx, runtime, result_type, rooted_result)
            })
        })
    })
}

/// MAP-INTO the destination list or vector, returning the destination.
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
        let destination_sequence = super::sequence_value(ctx, destination)?;
        let destination_values = values(ctx, destination_sequence)?;
        let sources = sequences
            .iter()
            .map(|sequence| values(ctx, *sequence))
            .collect::<Result<Vec<_>, _>>()?;
        let length = std::iter::once(destination_values.len())
            .chain(sources.iter().map(Vec::len))
            .min()
            .unwrap_or(0);
        rooted_nested(ctx, &sources, |ctx, sources| {
            scope_rooted_slice(ctx, &destination_values, |ctx, rooted_destination| {
                for index in 0..length {
                    let args = sources
                        .iter()
                        .map(|source| source.get(index).copied().ok_or(ObjectError::Layout))
                        .collect::<Result<Vec<_>, _>>()?;
                    let [_, function] = *roots;
                    *rooted_destination
                        .get_mut(index)
                        .ok_or(ObjectError::Layout)? =
                        call(ctx, runtime, caller, callback(ctx, function)?, &args)?.0;
                }
                let [destination, _] = *roots;
                let destination_sequence = super::sequence_value(ctx, destination)?;
                match destination_sequence {
                    Sequence::List(list) => {
                        let mut cursor = list_word(list);
                        for value in rooted_destination.iter().take(length).copied() {
                            ncl_object::rplaca(ctx, cursor, value)?;
                            cursor = ncl_object::cdr(ctx, cursor)?;
                        }
                    }
                    Sequence::Vector(vector) => {
                        let word: Word = vector.into();
                        for (index, value) in
                            rooted_destination.iter().take(length).copied().enumerate()
                        {
                            ncl_object::simple_vector_set(ctx, word, index, value)?;
                        }
                    }
                    Sequence::String(string) => {
                        let word: Word = string.into();
                        for (index, value) in
                            rooted_destination.iter().take(length).copied().enumerate()
                        {
                            let character = value
                                .as_character()
                                .and_then(char::from_u32)
                                .ok_or(ObjectError::TypeError)?;
                            ncl_object::string_set(ctx, word, index, character)?;
                        }
                    }
                    Sequence::BitVector(word) => {
                        for (index, value) in
                            rooted_destination.iter().take(length).copied().enumerate()
                        {
                            ncl_arrays::array_row_major_set(ctx, word, index, value)?;
                        }
                    }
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
                .map(|list| list_values(ctx, super::sequence_value(ctx, *list)?))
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
