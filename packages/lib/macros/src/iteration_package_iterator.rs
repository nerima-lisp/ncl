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
/// The iterator is a local function, not a local macro: an uninterned symbol
/// quoted inside a `MACROLET` expander is replaced by a keyword, so a macro
/// could not reach the `#:state` variable.
pub(super) fn expand_with_package_iterator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    ncl_object::with_roots(ctx, values, |ctx, roots| {
        let spec = elements(ctx, **roots.first().ok_or(ObjectError::TypeError)?)?;
        if spec.len() < 2 {
            return Err(ObjectError::TypeError);
        }
        let mut held = roots.iter().map(|root| **root).collect::<Vec<_>>();
        let spec_start = held.len();
        held.extend_from_slice(&spec);
        let (name, packages) = (spec_start, spec_start + 1);
        let type_indexes = (spec_start + 2..held.len()).collect::<Vec<_>>();
        symbol_name(ctx, spec[0])?; // check-added-lines: allow(index) spec length was validated above.
        let types = held_list(ctx, runtime, &mut held, &type_indexes)?;
        let quoted_types = held_form(ctx, runtime, &mut held, "QUOTE", &[types])?;
        let state_call = held_form(
            ctx,
            runtime,
            &mut held,
            "NCL-EXT::%PACKAGE-ITERATOR-STATE",
            &[packages, quoted_types],
        )?;
        let state = held_fresh_symbol(ctx, runtime, &mut held)?;
        let next_call = held_form(
            ctx,
            runtime,
            &mut held,
            "NCL-EXT::%PACKAGE-ITERATOR-NEXT",
            &[state],
        )?;
        let no_parameters = held.len();
        held.push(Word::NIL);
        let definition = held_list(ctx, runtime, &mut held, &[name, no_parameters, next_call])?;
        let definitions = held_list(ctx, runtime, &mut held, &[definition])?;
        let mut flet = vec![definitions];
        flet.extend(1..roots.len());
        let flet = held_form(ctx, runtime, &mut held, "FLET", &flet)?;
        let binding = held_list(ctx, runtime, &mut held, &[state, state_call])?;
        let bindings = held_list(ctx, runtime, &mut held, &[binding])?;
        let form = held_form(ctx, runtime, &mut held, "LET", &[bindings, flet])?;
        Ok(held[form]) // check-added-lines: allow(index) held_form returns the appended final slot.
    })
}
