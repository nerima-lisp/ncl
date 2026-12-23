//! `REDUCE`, split out of `higher_order.rs` to keep that file under the
//! project's line-count limit.

use ncl_object::{FunctionCaller, ObjectError, Runtime, Sequence, ThreadContext, Word};
use std::cell::Cell;

use super::{call, callback, fixed_roots, scope_rooted_slice, values};

fn apply_key<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    key_callback: Option<Word>,
    value: Word,
) -> Result<Word, ObjectError> {
    match key_callback {
        Some(key_callback) => {
            Ok(call(ctx, runtime, caller, callback(ctx, key_callback)?, &[value])?.0)
        }
        None => Ok(value),
    }
}

/// Options accepted by REDUCE beyond the function and sequence.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReduceOptions {
    pub key: Option<Word>,
    pub initial_value: Option<Word>,
    pub from_end: bool,
    pub start: usize,
    pub end: Option<usize>,
}

/// REDUCE with `:key`, `:initial-value`, `:from-end`, `:start`, and `:end`.
pub fn reduce<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    sequence: Sequence,
    options: ReduceOptions,
    caller: &mut C,
) -> Result<Word, ObjectError> {
    let ReduceOptions {
        key,
        initial_value: initial,
        from_end,
        start,
        end,
    } = options;
    let roots = [
        function,
        initial.unwrap_or(Word::NIL),
        key.unwrap_or(Word::NIL),
    ];
    fixed_roots(ctx, &roots, |ctx, roots| {
        let all_items = values(ctx, sequence)?;
        let end = end.unwrap_or(all_items.len());
        if start > end || end > all_items.len() {
            return Err(ObjectError::TypeError);
        }
        let mut items = all_items
            .get(start..end)
            .ok_or(ObjectError::Layout)?
            .to_vec();
        if from_end {
            items.reverse();
        }
        let [function, _, _] = roots.each_ref().map(Cell::get);
        callback(ctx, function)?;
        if items.is_empty() && initial.is_none() {
            // CLHS 17.2.1: an empty subsequence with no :initial-value calls
            // the reducing function with zero arguments.
            let [function, _, _] = roots.each_ref().map(Cell::get);
            let function_callback = callback(ctx, function)?;
            return Ok(call(ctx, runtime, caller, function_callback, &[])?.0);
        }
        if key.is_some() {
            let [_, _, key] = roots.each_ref().map(Cell::get);
            callback(ctx, key)?;
        }
        scope_rooted_slice(ctx, &items, |ctx, items| {
            let mut index = 0;
            let accumulator = if initial.is_some() {
                let [_, initial, _] = roots.each_ref().map(Cell::get);
                initial
            } else {
                let first = items.first().ok_or(ObjectError::TypeError)?.get();
                index = 1;
                let key_callback = if key.is_some() {
                    let [_, _, key] = roots.each_ref().map(Cell::get);
                    Some(key)
                } else {
                    None
                };
                apply_key(ctx, runtime, caller, key_callback, first)?
            };
            let accumulator_root = [accumulator];
            fixed_roots(ctx, &accumulator_root, |ctx, accumulator| {
                while index < items.len() {
                    let key_callback = if key.is_some() {
                        let [_, _, key] = roots.each_ref().map(Cell::get);
                        Some(key)
                    } else {
                        None
                    };
                    let element = apply_key(
                        ctx,
                        runtime,
                        caller,
                        key_callback,
                        items.get(index).ok_or(ObjectError::Layout)?.get(),
                    )?;
                    let [accumulated] = accumulator.each_ref().map(Cell::get);
                    let args = if from_end {
                        [element, accumulated]
                    } else {
                        [accumulated, element]
                    };
                    let [function, _, _] = roots.each_ref().map(Cell::get);
                    let function_callback = callback(ctx, function)?;
                    let next = call(ctx, runtime, caller, function_callback, &args)?.0;
                    let [slot] = accumulator;
                    slot.set(next);
                    index += 1;
                }
                let [value] = accumulator.each_ref().map(Cell::get);
                Ok(value)
            })
        })
    })
}
