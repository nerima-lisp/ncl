//! Moving values into the store variables of a place.

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word};

use super::{binding, form, sequence, wrap_let};
use crate::{fresh_symbol, list};

/// Evaluate `store_form` with `stores` bound to the values of the form `value`.
/// A store variable without a value is `NIL`.
pub(super) fn bind_stores(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stores: &[HeapRootedWord],
    store_form: &HeapRootedWord,
    value: Word,
) -> Result<Word, ObjectError> {
    if let [store] = stores {
        let store_binding = binding(ctx, runtime, store.get(), value)?;
        return wrap_let(ctx, runtime, "LET", &[store_binding], store_form.get());
    }
    if stores.is_empty() {
        return sequence(ctx, runtime, &[value, store_form.get()]);
    }
    let value = HeapRootedWord::new(ctx, value)?;
    let variables = stores.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let variables = list(ctx, runtime, &variables)?;
    form(
        ctx,
        runtime,
        "MULTIPLE-VALUE-BIND",
        &[variables, value.get(), store_form.get()],
    )
}

/// The form that yields what `stores` hold.
pub(super) fn stored_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stores: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    if let [store] = stores {
        return Ok(store.get());
    }
    let stores = stores.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    form(ctx, runtime, "VALUES", &stores)
}

/// Add a binding that keeps the values of the form `value`, and return the form
/// that yields them again. Only a place with `store_count` other than one needs
/// more than the primary value.
pub(super) fn keep_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    bindings: &mut Vec<HeapRootedWord>,
    store_count: usize,
    value: Word,
) -> Result<HeapRootedWord, ObjectError> {
    let value = HeapRootedWord::new(ctx, value)?;
    let variable = fresh_symbol(ctx, runtime)?;
    let variable = HeapRootedWord::new(ctx, variable)?;
    if store_count == 1 {
        let kept = binding(ctx, runtime, variable.get(), value.get())?;
        bindings.push(HeapRootedWord::new(ctx, kept)?);
        return Ok(variable);
    }
    let values = form(ctx, runtime, "MULTIPLE-VALUE-LIST", &[value.get()])?;
    let kept = binding(ctx, runtime, variable.get(), values)?;
    bindings.push(HeapRootedWord::new(ctx, kept)?);
    let values = form(ctx, runtime, "VALUES-LIST", &[variable.get()])?;
    HeapRootedWord::new(ctx, values)
}
