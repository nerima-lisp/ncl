//! Building sub-forms whose words stay rooted in one `held` accumulator.

use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

use super::{Result, designator_text};
use crate::form::{list, symbol};

pub(super) fn held_value(held: &[Word], index: usize) -> Result<Word> {
    held.get(index).copied().ok_or(ObjectError::TypeError)
}

/// Verify that `held[0]` is the symbol `name`, re-rooting `held` across the
/// (possibly allocating, first-use) lookup of that symbol.
///
/// `defining::ensure_form_operator` cannot be reused here: it interns its
/// own comparison symbol without taking `held`'s current backing storage as
/// a root, so under `gc_stress` an allocation inside it can leave every
/// value already copied into `held` pointing at stale, pre-collection
/// addresses.
pub(super) fn held_ensure_operator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
) -> Result<()> {
    held_symbol(ctx, runtime, held, name)?;
    let operator = held.pop().ok_or(ObjectError::TypeError)?;
    if held.first() == Some(&operator) {
        Ok(())
    } else {
        Err(ObjectError::TypeError)
    }
}

/// Append the word that `allocate` creates, refreshing `held` across it.
pub(super) fn held_allocation(
    ctx: &mut ThreadContext,
    held: &mut Vec<Word>,
    allocate: impl FnOnce(&mut ThreadContext) -> Result<Word>,
) -> Result<usize> {
    let (value, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let value = allocate(ctx)?;
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((value, refreshed))
    })?;
    *held = refreshed;
    held.push(value);
    Ok(held.len() - 1)
}

/// Build `(value-at-index...)` from already-held values and append it.
pub(super) fn held_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
) -> Result<usize> {
    let values = indexes
        .iter()
        .map(|index| held_value(held, *index))
        .collect::<Result<Vec<_>>>()?;
    held_allocation(ctx, held, |ctx| list(ctx, runtime, &values))
}

/// Build `(operator arg-at-index...)` from already-held values and append it.
pub(super) fn held_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    operator: &str,
    indexes: &[usize],
) -> Result<usize> {
    let mut form = Vec::with_capacity(indexes.len() + 1);
    form.push(held_symbol(ctx, runtime, held, operator)?);
    form.extend_from_slice(indexes);
    held_list(ctx, runtime, held, &form)
}

pub(super) fn held_quote(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
) -> Result<usize> {
    held_form(ctx, runtime, held, "QUOTE", &[index])
}

/// Hold `(QUOTE (name...))` with the string of each designator at `indexes`.
///
/// The names are one constant, so the depth of the form does not grow with
/// their number.
pub(super) fn held_quoted_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
) -> Result<usize> {
    let names = indexes
        .iter()
        .map(|index| held_designator_string(ctx, runtime, held, *index))
        .collect::<Result<Vec<_>>>()?;
    let names = held_list(ctx, runtime, held, &names)?;
    held_quote(ctx, runtime, held, names)
}

/// Hold `(MAPCAR (FUNCTION (LAMBDA (name) body)) (QUOTE (name...)))` for the
/// designators at `indexes`, where the body refers to the variable `name`.
pub(super) fn held_map_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (name, body): (usize, usize),
    indexes: &[usize],
) -> Result<usize> {
    let parameters = held_list(ctx, runtime, held, &[name])?;
    let lambda = held_form(ctx, runtime, held, "LAMBDA", &[parameters, body])?;
    let function = held_form(ctx, runtime, held, "FUNCTION", &[lambda])?;
    let names = held_quoted_names(ctx, runtime, held, indexes)?;
    held_form(ctx, runtime, held, "MAPCAR", &[function, names])
}

pub(super) fn held_designator_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    index: usize,
) -> Result<usize> {
    let word = held_value(held, index)?;
    let text = designator_text(ctx, word)?;
    held_string(ctx, runtime, held, &text)
}

pub(super) fn held_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    name: &str,
) -> Result<usize> {
    held_allocation(ctx, held, |ctx| symbol(ctx, runtime, name))
}

pub(super) fn held_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    text: &str,
) -> Result<usize> {
    let chars: Vec<char> = text.chars().collect();
    held_allocation(ctx, held, |ctx| {
        ncl_object::make_string(ctx, runtime, &chars)
    })
}
