use super::{Result, elements, held_form, held_fresh_symbol, held_list};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word, symbol_name};

/// `(WITH-PACKAGE-ITERATOR (name packages . types) . body)` expands to
///
/// ```lisp
/// (LET ((#:state (NCL-EXT::%PACKAGE-ITERATOR-STATE packages '(types...))))
///   (FLET ((name () (NCL-EXT::%PACKAGE-ITERATOR-NEXT #:state)))
///     . body))
/// ```
///
/// The iterator is a local function, not a local macro: compiling a `MACROLET`
/// expander replaces an uninterned symbol quoted inside it by another one, so a
/// macro could not reach the `#:state` variable.
pub(super) fn expand_with_package_iterator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    ncl_object::with_roots(ctx, values, |ctx, roots| {
        roots
            .first()
            .ok_or(ObjectError::TypeError)
            .and_then(|first| elements(ctx, **first))
            .and_then(|spec| {
                let [name_word, _, ..] = spec.as_slice() else {
                    return Err(ObjectError::TypeError);
                };
                let mut held = roots.iter().map(|root| **root).collect::<Vec<_>>();
                let spec_start = held.len();
                held.extend_from_slice(&spec);
                let type_indexes = (spec_start + 2..held.len()).collect::<Vec<_>>();
                symbol_name(ctx, *name_word).and_then(|_| {
                    assemble(
                        ctx,
                        runtime,
                        &mut held,
                        (spec_start, spec_start + 1),
                        (&type_indexes, roots.len()),
                    )
                })
            })
    })
}

/// Builds the `LET` form from `(name, packages)` held indexes, the type
/// indexes and the body length, then returns the finished form.
fn assemble(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    (name, packages): (usize, usize),
    (type_indexes, body_len): (&[usize], usize),
) -> Result {
    held_list(ctx, runtime, held, type_indexes)
        .and_then(|types| held_form(ctx, runtime, held, "QUOTE", &[types]))
        .and_then(|quoted| {
            held_form(
                ctx,
                runtime,
                held,
                "NCL-EXT::%PACKAGE-ITERATOR-STATE",
                &[packages, quoted],
            )
        })
        .and_then(|state_call| {
            held_fresh_symbol(ctx, runtime, held).and_then(|state| {
                held_form(
                    ctx,
                    runtime,
                    held,
                    "NCL-EXT::%PACKAGE-ITERATOR-NEXT",
                    &[state],
                )
                .and_then(|next_call| {
                    let no_parameters = held.len();
                    held.push(Word::NIL);
                    held_list(ctx, runtime, held, &[name, no_parameters, next_call])
                })
                .and_then(|definition| held_list(ctx, runtime, held, &[definition]))
                .and_then(|definitions| {
                    let mut flet = vec![definitions];
                    flet.extend(1..body_len);
                    held_form(ctx, runtime, held, "FLET", &flet)
                })
                .and_then(|flet| {
                    held_list(ctx, runtime, held, &[state, state_call])
                        .and_then(|binding| held_list(ctx, runtime, held, &[binding]))
                        .and_then(|bindings| {
                            held_form(ctx, runtime, held, "LET", &[bindings, flet])
                        })
                })
            })
        })
        .map(|form| held[form]) // check-added-lines: allow(index) held_form returns the appended final slot.
}
