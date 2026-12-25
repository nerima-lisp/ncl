//! The `-IF`/`-IF-NOT` predicate-based sequence functions, split out of
//! `selection.rs` to keep that file under the project's line-count limit.

use ncl_object::{FunctionCaller, ObjectError, Runtime, ThreadContext, Word};

use super::selection_inline::fixnum_predicate;
use super::{
    SelectionOptions, bounds, call_rooted, element, inline_matches, rooted_cells, rooted_elements,
    visiting_order,
};

/// Indices matching a one-argument predicate applied to the (optionally
/// keyed) elements of `values`, honouring `:key`, `:start`, `:end`,
/// `:from-end`, and `:count`. Backs the `-IF` and `-IF-NOT` sequence
/// functions (`FIND-IF`, `POSITION-IF`, `COUNT-IF`, `REMOVE-IF`,
/// `SUBSTITUTE-IF`, and their `-NOT` counterparts); `negate` selects the
/// `-IF-NOT` sense.
pub fn matching_indices_if<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    predicate: Word,
    options: SelectionOptions,
    negate: bool,
) -> Result<Vec<usize>, ObjectError> {
    let (start, end) = bounds(options, values.len())?;
    let limit = options.count.unwrap_or(usize::MAX);
    let mut order = visiting_order(start, end, options.from_end).peekable();
    let has_key = options.key.is_some_and(|key| key != Word::NIL);
    let inline = fixnum_predicate(ctx, runtime, predicate).filter(|_| !has_key);
    let mut found = inline_matches(values, &mut order, limit, |item| {
        Some(inline?(item.as_fixnum()?) != negate)
    })?;
    if found.len() >= limit || order.peek().is_none() {
        return Ok(found);
    }
    let mut words = [predicate, options.key.unwrap_or(Word::NIL), Word::NIL];
    rooted_elements(ctx, values, |ctx, values| {
        rooted_cells(ctx, &mut words, |ctx, words| {
            let [predicate, key, keyed] = words else {
                return Err(ObjectError::Layout);
            };
            for index in order {
                keyed.set(element(values, index)?);
                if has_key {
                    let item = keyed.get();
                    keyed.set(call_rooted(caller, ctx, runtime, key.get(), &[item])?);
                }
                let argument = keyed.get();
                let truth = call_rooted(caller, ctx, runtime, predicate.get(), &[argument])?;
                if (truth != Word::NIL) != negate {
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

pub fn find_if<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    predicate: Word,
    mut options: SelectionOptions,
    negate: bool,
) -> Result<Word, ObjectError> {
    options.count = Some(1);
    let Some(index) =
        matching_indices_if(ctx, runtime, caller, values, predicate, options, negate)?
            .first()
            .copied()
    else {
        return Ok(Word::NIL);
    };
    values.get(index).copied().ok_or(ObjectError::Layout)
}

pub fn position_if<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    predicate: Word,
    mut options: SelectionOptions,
    negate: bool,
) -> Result<Word, ObjectError> {
    options.count = Some(1);
    let index = matching_indices_if(ctx, runtime, caller, values, predicate, options, negate)?
        .first()
        .copied();
    index.map_or(Ok(Word::NIL), |index| {
        i64::try_from(index)
            .map(Word::fixnum)
            .map_err(|_| ObjectError::TypeError)
    })
}

pub fn count_if<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &mut [Word], // check-added-lines: allow(index) slice type
    predicate: Word,
    mut options: SelectionOptions,
    negate: bool,
) -> Result<Word, ObjectError> {
    options.count = None;
    let count = i64::try_from(
        matching_indices_if(ctx, runtime, caller, values, predicate, options, negate)?.len(),
    )
    .map_err(|_| ObjectError::TypeError)?;
    Ok(Word::fixnum(count))
}
