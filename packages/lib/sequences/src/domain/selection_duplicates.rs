use super::{
    InlineTest, SelectionOptions, bounds, call_rooted, element, matches, rooted_cells,
    rooted_elements, visiting_order,
};
use ncl_object::{FunctionCaller, ObjectError, Runtime, ThreadContext, Word};
use std::cell::Cell;

pub fn remove_duplicates<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    values: &[Word], // check-added-lines: allow(index) slice type
    options: SelectionOptions,
) -> Result<Vec<Word>, ObjectError> {
    if options.count.is_some() {
        return Err(ObjectError::TypeError);
    }
    let (start, end) = bounds(options, values.len())?;
    rooted_elements(ctx, &mut values.to_vec(), |ctx, items| {
        let mut tests = [
            options.test.unwrap_or(Word::NIL),
            options.test_not.unwrap_or(Word::NIL),
        ];
        let removed = if let Some(key) = options.key {
            let mut keys = vec![Word::NIL; items.len()];
            rooted_cells(ctx, &mut tests, |ctx, tests| {
                rooted_cells(ctx, &mut keys, |ctx, keys| {
                    rooted_cells(ctx, &mut [key], |ctx, designator| {
                        for index in start..end {
                            let key = element(designator, 0)?;
                            let item = element(items, index)?;
                            let keyed = call_rooted(caller, ctx, runtime, key, &[item])?;
                            keys.get(index).ok_or(ObjectError::Layout)?.set(keyed);
                        }
                        Ok(())
                    })?;
                    duplicates(ctx, runtime, caller, keys, options, tests)
                })
            })
        } else {
            rooted_cells(ctx, &mut tests, |ctx, tests| {
                duplicates(ctx, runtime, caller, items, options, tests)
            })
        }?;
        Ok(items
            .iter()
            .zip(removed)
            .filter(|(_, removed)| !removed)
            .map(|(item, _)| item.get())
            .collect())
    })
}

/// Mark every element whose key matches the key of one that is kept. `keys` and
/// `tests`, the `:test` and `:test-not` functions, are rooted.
fn duplicates<C: FunctionCaller>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    caller: &mut C,
    keys: &[Cell<Word>],
    options: SelectionOptions,
    tests: &[Cell<Word>],
) -> Result<Vec<bool>, ObjectError> {
    let (start, end) = bounds(options, keys.len())?;
    let inline = InlineTest::of(ctx, runtime, options);
    let mut removed = vec![false; keys.len()];
    let mut retained = Vec::new();
    for index in visiting_order(start, end, !options.from_end) {
        let mut duplicate = false;
        for previous in retained.iter().copied() {
            let candidate = element(keys, index)?;
            let prior = element(keys, previous)?;
            duplicate = match inline.and_then(|test| test.matches(ctx, candidate, prior)) {
                Some(matched) => matched,
                None => {
                    let options = SelectionOptions {
                        test: options.test.map(|_| element(tests, 0)).transpose()?,
                        test_not: options.test_not.map(|_| element(tests, 1)).transpose()?,
                        ..options
                    };
                    matches(caller, ctx, runtime, options, candidate, prior)?
                }
            };
            if duplicate {
                break;
            }
        }
        if duplicate {
            *removed.get_mut(index).ok_or(ObjectError::Layout)? = true;
        } else {
            retained.push(index);
        }
    }
    Ok(removed)
}
