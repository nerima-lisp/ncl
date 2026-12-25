//! Forms that apply one `DEFPACKAGE` option to all of its names.

use ncl_object::{Runtime, ThreadContext, Word};

use super::{Result, held_allocation, held_designator_string, held_form, held_list, held_quote};
use crate::form::fresh_symbol;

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

/// Hold the form that interns the designators at `indexes` in `package` and
/// exports the symbols.
pub(super) fn held_export(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    indexes: &[usize],
    package: usize,
) -> Result<usize> {
    let name = held_allocation(ctx, held, |ctx| fresh_symbol(ctx, runtime))?;
    let intern = held_form(ctx, runtime, held, "INTERN", &[name, package])?;
    let symbols = held_map_names(ctx, runtime, held, (name, intern), indexes)?;
    held_form(ctx, runtime, held, "EXPORT", &[symbols, package])
}
