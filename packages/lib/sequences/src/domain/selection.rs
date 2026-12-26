//! Common Lisp selection and matching operations.

//!
//! The implementation keeps a rooted snapshot of a sequence while calling
//! Lisp functions.  This is important: a key or predicate may allocate and
//! move every object in the sequence.

use ncl_object::{
    FunctionArguments, FunctionCaller, FunctionDesignator, MultipleValues, ObjectError, Runtime,
    Sequence, ThreadContext, Word,
};
use std::cell::Cell;
use std::iter::Peekable;
#[path = "selection_inline.rs"]
mod selection_inline;
#[path = "selection_options.rs"]
mod selection_options;
#[path = "selection_values.rs"]
mod selection_values;
use self::selection_inline::InlineTest;
pub use self::selection_options::{PairSelectionOptions, parse_pair_options};
pub use self::selection_options::{
    SelectionOptionMode, SelectionOptions, parse_options, parse_options_single,
    parse_options_with_minimum,
};
pub use self::selection_values::sequence_values;

pub fn list_from_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &mut [Word], // check-added-lines: allow(index) slice type
) -> Result<Word, ObjectError> {
    selection_values::list_from_values(ctx, runtime, values)
}

pub fn object_sequence(ctx: &mut ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    selection_values::object_sequence(ctx, word)
}

fn scope_roots<T>(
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

fn scope_rooted_slice<T>(
    ctx: &mut ThreadContext,
    values: &[Word],
    f: impl FnOnce(&mut ThreadContext, &mut [Word]) -> Result<T, ObjectError>, // check-added-lines: allow(index) slice type
) -> Result<T, ObjectError> {
    ncl_object::with_rooted_slice(ctx, values, f)
}

/// Run `f` with `values` registered as roots. `f` reads them through cells, which
/// a collection rewrites in place.
fn rooted_cells<T>(
    ctx: &mut ThreadContext,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    f: impl FnOnce(&mut ThreadContext, &[Cell<Word>]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let token = ctx.thread_access().register_root_set(values);
    let result = f(ctx, Cell::from_mut(values).as_slice_of_cells());
    if ctx.thread_access().pop_root(token) {
        result
    } else {
        Err(ObjectError::RootStackCorrupted)
    }
}

/// Like [`rooted_cells`] for the elements of a sequence. Fixnums never move, so
/// elements that are all fixnums are not registered.
fn rooted_elements<T>(
    ctx: &mut ThreadContext,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    f: impl FnOnce(&mut ThreadContext, &[Cell<Word>]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    if values.iter().all(|value| value.is_fixnum()) {
        f(ctx, Cell::from_mut(values).as_slice_of_cells())
    } else {
        rooted_cells(ctx, values, f)
    }
}

/// The element at `index` as the last collection left it.
fn element(values: &[Cell<Word>], index: usize) -> Result<Word, ObjectError> {
    values.get(index).map(Cell::get).ok_or(ObjectError::Layout)
}

fn function(ctx: &ThreadContext, word: Word) -> Result<FunctionDesignator, ObjectError> {
    FunctionDesignator::try_from_word(ctx, word)
}

fn call_one<C: FunctionCaller>(
    caller: &mut C,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
    argument: Word,
) -> Result<Word, ObjectError> {
    let roots = [designator, argument];
    fixed_roots(ctx, &roots, |ctx, roots| {
        let [designator, argument] = *roots;
        let mut values = MultipleValues::new();
        caller.call_function(
            ctx,
            runtime,
            function(ctx, designator)?,
            FunctionArguments::new(&[argument]),
            &mut values,
        )
    })
}

/// Call `designator`. The caller keeps it and `arguments` rooted.
fn call_rooted<C: FunctionCaller>(
    caller: &mut C,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    caller.call_function(
        ctx,
        runtime,
        function(ctx, designator)?,
        FunctionArguments::new(arguments),
        &mut MultipleValues::new(),
    )
}

/// Whether `object` and the element key `keyed` satisfy the test in `options`.
/// The caller keeps every word rooted.
fn matches<C: FunctionCaller>(
    caller: &mut C,
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    options: SelectionOptions,
    keyed: Word,
    object: Word,
) -> Result<bool, ObjectError> {
    let (test, expected) = match (options.test, options.test_not) {
        (Some(test), _) => (test, true), // check-added-lines: allow(wildcard) a tuple field
        (None, Some(test_not)) => (test_not, false),
        (None, None) => return Ok(ncl_lib_numbers::eql_words(ctx, keyed, object)),
    };
    let result = call_rooted(caller, ctx, runtime, test, &[object, keyed])?;
    Ok((result != Word::NIL) == expected)
}

fn bounds(options: SelectionOptions, length: usize) -> Result<(usize, usize), ObjectError> {
    bounds_from(options.start, options.end, length)
}

fn bounds_from(
    start: usize,
    end: Option<usize>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let end = end.unwrap_or(length);
    if start > end || end > length {
        Err(ObjectError::TypeError)
    } else {
        Ok((start, end))
    }
}

/// The indices of `start..end` in the order a selection visits them.
fn visiting_order(start: usize, end: usize, from_end: bool) -> impl Iterator<Item = usize> {
    (start..end).map(move |index| {
        if from_end {
            end - 1 - (index - start)
        } else {
            index
        }
    })
}

/// Take from `order` the leading elements that `decide` settles, and return the
/// matches among them. Stops after `limit` matches.
fn inline_matches(
    values: &[Word],
    order: &mut Peekable<impl Iterator<Item = usize>>,
    limit: usize,
    decide: impl Fn(Word) -> Option<bool>,
) -> Result<Vec<usize>, ObjectError> {
    let mut found = Vec::new();
    while found.len() < limit
        && let Some(index) = order.peek().copied()
        && let Some(matched) = decide(*values.get(index).ok_or(ObjectError::Layout)?)
    {
        order.next();
        if matched {
            found.push(index);
        }
    }
    Ok(found)
}

pub fn matching_indices<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    object: Word,
    options: SelectionOptions,
) -> Result<Vec<usize>, ObjectError> {
    let given = |designator: Word| (designator != Word::NIL).then_some(designator);
    let options = SelectionOptions {
        key: options.key.and_then(given),
        test: options.test.and_then(given),
        test_not: options.test_not.and_then(given),
        ..options
    };
    let (start, end) = bounds(options, values.len())?;
    let limit = options.count.unwrap_or(usize::MAX);
    let mut order = visiting_order(start, end, options.from_end).peekable();
    let inline = InlineTest::of(ctx, runtime, options).filter(|_| options.key.is_none());
    let mut found = inline_matches(values, &mut order, limit, |item| {
        inline?.matches(ctx, item, object)
    })?;
    if found.len() >= limit || order.peek().is_none() {
        return Ok(found);
    }
    let mut words = [
        object,
        options.key.unwrap_or(Word::NIL),
        options.test.unwrap_or(Word::NIL),
        options.test_not.unwrap_or(Word::NIL),
        Word::NIL,
    ];
    rooted_elements(ctx, values, |ctx, values| {
        rooted_cells(ctx, &mut words, |ctx, words| {
            let [object, key, test, test_not, keyed] = words else {
                return Err(ObjectError::Layout);
            };
            for index in order {
                keyed.set(element(values, index)?);
                if options.key.is_some() {
                    let item = keyed.get();
                    keyed.set(call_rooted(caller, ctx, runtime, key.get(), &[item])?);
                }
                let options = SelectionOptions {
                    test: options.test.map(|_| test.get()),
                    test_not: options.test_not.map(|_| test_not.get()),
                    ..options
                };
                if matches(caller, ctx, runtime, options, keyed.get(), object.get())? {
                    found.push(index);
                    if found.len() >= limit {
                        break;
                    }
                }
            }
            Ok(found)
        })
    })
}

pub fn find<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    object: Word,
    mut options: SelectionOptions,
) -> Result<Word, ObjectError> {
    options.count = Some(1);
    let Some(index) = matching_indices(ctx, runtime, caller, values, object, options)?
        .first()
        .copied()
    else {
        return Ok(Word::NIL);
    };
    values.get(index).copied().ok_or(ObjectError::Layout)
}

pub fn position<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    object: Word,
    mut options: SelectionOptions,
) -> Result<Word, ObjectError> {
    options.count = Some(1);
    let index = matching_indices(ctx, runtime, caller, values, object, options)?
        .first()
        .copied();
    index.map_or(Ok(Word::NIL), |index| {
        i64::try_from(index)
            .map(Word::fixnum)
            .map_err(|_| ObjectError::TypeError)
    })
}

pub fn count<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    object: Word,
    mut options: SelectionOptions,
) -> Result<Word, ObjectError> {
    options.count = None;
    let count =
        i64::try_from(matching_indices(ctx, runtime, caller, values, object, options)?.len())
            .map_err(|_| ObjectError::TypeError)?;
    Ok(Word::fixnum(count))
}

#[path = "selection_if.rs"]
mod selection_if;
pub use selection_if::{count_if, find_if, matching_indices_if, position_if};

#[path = "selection_duplicates.rs"]
mod selection_duplicates;
pub use selection_duplicates::remove_duplicates;

#[path = "selection_search.rs"]
mod selection_search;
pub use selection_search::{mismatch_pair, search_pair};
