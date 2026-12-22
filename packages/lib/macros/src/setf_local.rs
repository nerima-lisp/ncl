//! Places that the lexical environment defines.

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};

use super::{defsetf, form, place_with_macro_limit};
use crate::{PlaceRegistry, SetfExpansion, fresh_symbol};

/// Expand a symbol place: a symbol macro's expansion, or else a variable.
pub(super) fn symbol_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry,
    place: Word,
    remaining: usize,
) -> Result<SetfExpansion, ObjectError> {
    let place = HeapRootedWord::new(ctx, place)?;
    if let Some(expansion) =
        crate::environment::expand_once(ctx, runtime, place.get(), registry.environment())?
    {
        let next_remaining = remaining.checked_sub(1).ok_or(ObjectError::TypeError)?;
        return place_with_macro_limit(ctx, runtime, registry, expansion, next_remaining);
    }
    let store = fresh_symbol(ctx, runtime)?;
    let store = HeapRootedWord::new(ctx, store)?;
    let store_form = form(ctx, runtime, "SETQ", &[place.get(), store.get()])?;
    Ok(SetfExpansion {
        temporary_variables: Vec::new(),
        value_forms: Vec::new(),
        store_variables: vec![store.get()],
        store_form,
        access_form: place.get(),
    })
}

/// Expand a place `(operator argument*)` whose operator is a local definition,
/// which hides every global setf method of its name. `None` means the operator
/// has no local definition.
pub(super) fn local_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry,
    place: Word,
    parts: &[HeapRootedWord],
    remaining: usize,
) -> Result<Option<SetfExpansion>, ObjectError> {
    let (operator, arguments) = parts.split_first().ok_or(ObjectError::TypeError)?;
    if crate::environment::local_operator(ctx, runtime, registry.environment(), operator.get())?
        .is_none()
    {
        return Ok(None);
    }
    if let Some(expansion) =
        crate::environment::expand_once(ctx, runtime, place, registry.environment())?
    {
        let next_remaining = remaining.checked_sub(1).ok_or(ObjectError::TypeError)?;
        return place_with_macro_limit(ctx, runtime, registry, expansion, next_remaining).map(Some);
    }
    let arguments = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    let expansion = defsetf::function_place(ctx, runtime, operator.get(), &arguments)?;
    validate_expansion(&expansion)?;
    Ok(Some(expansion))
}

pub(super) const fn validate_expansion(expansion: &SetfExpansion) -> Result<(), ObjectError> {
    if expansion.temporary_variables.len() != expansion.value_forms.len()
        || expansion.store_variables.len() != 1
    {
        return Err(ObjectError::TypeError);
    }
    Ok(())
}
