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
    designated_list, list_items, load_designated_packages, package_designator, status_word,
    string_designator_text, with_rooted_words,
};

const fn program_error(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

fn accessibility(ctx: &mut ThreadContext, word: Word) -> Result<FindStatus, ObjectError> {
    string_designator_text(ctx, word).and_then(|text| match text.as_str() {
        "INTERNAL" => Ok(FindStatus::Internal),
        "EXTERNAL" => Ok(FindStatus::External),
        "INHERITED" => Ok(FindStatus::Inherited),
        _ => Err(program_error(ctx)), // check-added-lines: allow(wildcard) only the three CLHS accessibility keywords are valid
    })
}

fn wanted_statuses(ctx: &mut ThreadContext, types: Word) -> Result<Vec<FindStatus>, ObjectError> {
    list_items(ctx, types)
        .and_then(|items| {
            items
                .into_iter()
                .map(|word| accessibility(ctx, word))
                .collect::<Result<Vec<_>, _>>()
        })
        .and_then(|wanted| {
            if wanted.is_empty() {
                Err(program_error(ctx))
            } else {
                Ok(wanted)
            }
        })
}

/// Collect `(symbol, package)` word pairs and their statuses for every accessible
/// symbol of `designators` whose status is in `wanted`.
fn matching_entries(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designators: Word,
    wanted: &[FindStatus],
) -> Result<(Vec<Word>, Vec<FindStatus>), ObjectError> {
    designated_list(ctx, designators).and_then(|packages| {
        let mut roots = Vec::new();
        let mut statuses = Vec::new();
        packages
            .into_iter()
            .try_for_each(|designator| {
                package_designator(ctx, runtime, designator).and_then(|package| {
                    collect_package_symbols(ctx, package, PackageIterationMode::Accessible)
                        .and_then(|symbols| {
                            symbols.into_iter().try_for_each(|symbol| {
                                symbol_name(ctx, symbol)
                                    .and_then(|name| package.find_symbol(ctx, name))
                                    .map(|found| {
                                        if let Some((_, status)) = found
                                            && wanted.contains(&status)
                                        {
                                            roots.extend([symbol, package.as_word()]);
                                            statuses.push(status);
                                        }
                                    })
                            })
                        })
                })
            })
            .map(|()| (roots, statuses))
    })
}

/// Root slots after the `(symbol, package)` pairs: the pair index, then the
/// accumulated list, the keyword and the entry under construction.
struct Slots {
    symbol: usize,
    accumulator: usize,
    keyword: usize,
    entry: usize,
}

fn prepend_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    roots: &mut [Word],
    slots: &Slots,
    status: FindStatus,
) -> Result<(), ObjectError> {
    let Slots {
        symbol,
        accumulator,
        keyword,
        entry,
    } = *slots;
    status_word(ctx, runtime, status)
        .and_then(|word| {
            roots[keyword] = word; // check-added-lines: allow(index) scratch slots were appended by the caller.
            ncl_object::make_cons(ctx, runtime, roots[symbol + 1], Word::NIL) // check-added-lines: allow(index) each pair has a package slot.
        })
        .and_then(|tail| {
            roots[entry] = tail; // check-added-lines: allow(index) scratch slots were appended by the caller.
            ncl_object::make_cons(ctx, runtime, roots[keyword], tail) // check-added-lines: allow(index) scratch slots were appended by the caller.
        })
        .and_then(|tail| {
            roots[entry] = tail; // check-added-lines: allow(index) scratch slots were appended by the caller.
            ncl_object::make_cons(ctx, runtime, roots[symbol], tail) // check-added-lines: allow(index) pairs precede the scratch slots.
        })
        .and_then(|item| {
            roots[entry] = item; // check-added-lines: allow(index) scratch slots were appended by the caller.
            ncl_object::make_cons(ctx, runtime, item, roots[accumulator]) // check-added-lines: allow(index) scratch slots were appended by the caller.
        })
        .map(|list| {
            roots[accumulator] = list; // check-added-lines: allow(index) scratch slots were appended by the caller.
        })
}

/// `(%PACKAGE-ITERATOR-STATE packages types)`: a one-slot box holding the
/// remaining `(symbol accessibility package)` entries.
pub(super) fn package_iterator_state(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(1)
        .and_then(|types| wanted_statuses(ctx, types))
        .and_then(|wanted| {
            let designators = designated_list(ctx, args.required(0)?)?;
            load_designated_packages(ctx, runtime, &designators)?;
            args.required(0)
                .and_then(|designators| matching_entries(ctx, runtime, designators, &wanted))
        })
        .and_then(|(mut roots, statuses)| {
            let slots = Slots {
                symbol: 0,
                accumulator: roots.len(),
                keyword: roots.len() + 1,
                entry: roots.len() + 2,
            };
            roots.extend([Word::NIL; 3]);
            with_rooted_words(ctx, &mut roots, |ctx, roots| {
                statuses
                    .iter()
                    .enumerate()
                    .rev()
                    .try_for_each(|(index, status)| {
                        let slots = Slots {
                            symbol: index * 2,
                            ..slots
                        };
                        prepend_entry(ctx, runtime, roots, &slots, *status)
                    })
                    .and_then(|()| {
                        ncl_object::make_cons(ctx, runtime, roots[slots.accumulator], Word::NIL) // check-added-lines: allow(index) scratch slots were appended above.
                    })
            })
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
    args.required(0).and_then(|state| {
        ncl_object::car(ctx, state).and_then(|remaining| {
            if remaining == Word::NIL {
                return Ok(Word::NIL);
            }
            ncl_object::car(ctx, remaining)
                .and_then(|entry| list_items(ctx, entry))
                .and_then(|entry| {
                    let [symbol, status, package] = entry.as_slice() else {
                        return Err(ObjectError::TypeError);
                    };
                    ncl_object::cdr(ctx, remaining)
                        .and_then(|rest| ncl_object::rplaca(ctx, state, rest))
                        .map(|_| {
                            values.set(&[Word::TRUE, *symbol, *status, *package]);
                            Word::TRUE
                        })
                })
        })
    })
}

#[cfg(test)]
#[path = "../tests/package_iterator.rs"]
mod tests;
