//! Runtime support for `WITH-PACKAGE-ITERATOR`.
//!
//! The macro binds a box built by `%PACKAGE-ITERATOR-STATE` and expands its
//! local iterator macro into `%PACKAGE-ITERATOR-NEXT` calls on that box.

use ncl_object::{
    BuiltinArgs, FindStatus, LispError, MultipleValues, ObjectError, ProgramError, Runtime,
    ThreadContext, Word, symbol_name,
};

use super::register::{PackageIterationMode, collect_package_symbols};
use super::{
    list_items, package_designator, status_word, string_designator_text, with_rooted_words,
};

const fn program_error(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

fn accessibility(ctx: &mut ThreadContext, word: Word) -> Result<FindStatus, ObjectError> {
    match string_designator_text(ctx, word)?.as_str() {
        "INTERNAL" => Ok(FindStatus::Internal),
        "EXTERNAL" => Ok(FindStatus::External),
        "INHERITED" => Ok(FindStatus::Inherited),
        _ => Err(program_error(ctx)), // check-added-lines: allow(wildcard) only the three CLHS accessibility keywords are valid
    }
}

/// `(%PACKAGE-ITERATOR-STATE packages types)`: a one-slot box holding the
/// remaining `(symbol accessibility package)` entries.
pub(super) fn package_iterator_state(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let wanted = list_items(ctx, args.required(1)?)?
        .into_iter()
        .map(|word| accessibility(ctx, word))
        .collect::<Result<Vec<_>, _>>()?;
    if wanted.is_empty() {
        return Err(program_error(ctx));
    }
    let designators = args.required(0)?;
    let packages = if designators.is_cons() || designators == Word::NIL {
        list_items(ctx, designators)?
    } else {
        vec![designators]
    };
    let mut roots = Vec::new();
    let mut statuses = Vec::new();
    for designator in packages {
        let package = package_designator(ctx, runtime, designator)?;
        for symbol in collect_package_symbols(ctx, package, PackageIterationMode::Accessible)? {
            let name = symbol_name(ctx, symbol)?;
            if let Some((_, status)) = package.find_symbol(ctx, name)?
                && wanted.contains(&status)
            {
                roots.extend([symbol, package.as_word()]);
                statuses.push(status);
            }
        }
    }
    // Slots after the pairs: accumulated list, keyword, entry under construction.
    let (accumulator, keyword, entry) = (roots.len(), roots.len() + 1, roots.len() + 2);
    roots.extend([Word::NIL; 3]);
    with_rooted_words(ctx, &mut roots, |ctx, roots| {
        for (index, status) in statuses.iter().enumerate().rev() {
            let symbol_slot = index * 2; // check-added-lines: allow(index) pairs precede the three scratch slots.
            roots[keyword] = status_word(ctx, runtime, *status)?; // check-added-lines: allow(index) scratch slots were appended above.
            let package = roots[symbol_slot + 1]; // check-added-lines: allow(index) each pair has a package slot.
            roots[entry] = ncl_object::make_cons(ctx, runtime, package, Word::NIL)?; // check-added-lines: allow(index) scratch slots were appended above.
            roots[entry] = ncl_object::make_cons(ctx, runtime, roots[keyword], roots[entry])?; // check-added-lines: allow(index) scratch slots were appended above.
            roots[entry] = ncl_object::make_cons(ctx, runtime, roots[symbol_slot], roots[entry])?; // check-added-lines: allow(index) pairs precede the scratch slots.
            roots[accumulator] =
                ncl_object::make_cons(ctx, runtime, roots[entry], roots[accumulator])?; // check-added-lines: allow(index) scratch slots were appended above.
        }
        ncl_object::make_cons(ctx, runtime, roots[accumulator], Word::NIL) // check-added-lines: allow(index) scratch slots were appended above.
    })
}

/// `(%PACKAGE-ITERATOR-NEXT box)`: pop the next entry as
/// `(values t symbol accessibility package)`, or return NIL when exhausted.
pub(super) fn package_iterator_next(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let state = args.required(0)?;
    let remaining = ncl_object::car(ctx, state)?;
    if remaining == Word::NIL {
        return Ok(Word::NIL);
    }
    let entry = list_items(ctx, ncl_object::car(ctx, remaining)?)?;
    let [symbol, status, package] = entry.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    ncl_object::rplaca(ctx, state, ncl_object::cdr(ctx, remaining)?)?;
    values.set(&[Word::TRUE, *symbol, *status, *package]);
    Ok(Word::TRUE)
}

#[cfg(test)]
#[path = "../tests/package_iterator.rs"]
mod tests;
