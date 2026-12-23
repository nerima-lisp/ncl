//! Places whose expansion depends on another place or on a function name:
//! `APPLY`, `GETF`, `LDB`, `MASK-FIELD`, and `VALUES`.

use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, symbol_name};

use super::stores::stored_values;
use super::{
    RootedExpansion, form, place_value, place_with_macro_limit, sequence, store_place_prebound,
};
use crate::setf_places::fresh_temporaries;
use crate::{PlaceRegistry, SetfExpansion, elements, fresh_symbol, list, symbol};

type Result<T = Word> = std::result::Result<T, ObjectError>;

type NestedExpander = fn(
    &mut ThreadContext,
    &Runtime,
    PlaceRegistry<'_>,
    &[HeapRootedWord],
    usize,
) -> Result<SetfExpansion>;

/// Expand a place `(operator argument*)` of this module. `None` means the
/// operator is not one of them.
pub(super) fn nested_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    parts: &[HeapRootedWord],
    remaining: usize,
) -> Result<Option<SetfExpansion>> {
    let (operator, arguments) = parts.split_first().ok_or(ObjectError::TypeError)?;
    for (name, expand) in [
        ("APPLY", apply_place as NestedExpander),
        ("GETF", getf_place),
        ("LDB", ldb_place),
        ("MASK-FIELD", mask_field_place),
        ("VALUES", values_place),
    ] {
        if symbol(ctx, runtime, name)? == operator.get() {
            let remaining = remaining.checked_sub(1).ok_or(ObjectError::TypeError)?;
            return expand(ctx, runtime, registry, arguments, remaining).map(Some);
        }
    }
    Ok(None)
}

fn inner_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    place: &HeapRootedWord,
    remaining: usize,
) -> Result<RootedExpansion> {
    let expansion = place_with_macro_limit(ctx, runtime, registry, place.get(), remaining)?;
    RootedExpansion::new(ctx, expansion)
}

fn fresh_root(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<HeapRootedWord> {
    let symbol = fresh_symbol(ctx, runtime)?;
    HeapRootedWord::new(ctx, symbol)
}

fn words(roots: &[HeapRootedWord]) -> Vec<Word> {
    roots.iter().map(HeapRootedWord::get).collect()
}

/// Store the value of the form `value` in the place `place`.
fn store_inner(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    place: &HeapRootedWord,
    inner: &RootedExpansion,
    value: Word,
) -> Result<HeapRootedWord> {
    let value = place_value(ctx, runtime, place.get(), value)?;
    let value = HeapRootedWord::new(ctx, value)?;
    let stored = store_place_prebound(ctx, runtime, &inner.current(), value.get())?;
    HeapRootedWord::new(ctx, stored)
}

/// `(ldb bytespec place)` and `(mask-field bytespec place)`: `deposit` combines
/// the new byte with the integer in `place`.
fn byte_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    remaining: usize,
    access: &str,
    deposit: &str,
) -> Result<SetfExpansion> {
    let [byte_specifier, place] = arguments else {
        return Err(ObjectError::TypeError);
    };
    let inner = inner_place(ctx, runtime, registry, place, remaining)?.with_one_store()?;
    let byte = fresh_root(ctx, runtime)?;
    let store = fresh_root(ctx, runtime)?;
    let integer = form(
        ctx,
        runtime,
        deposit,
        &[store.get(), byte.get(), inner.access_form.get()],
    )?;
    let stored = store_inner(ctx, runtime, place, &inner, integer)?;
    let store_form = sequence(ctx, runtime, &[stored.get(), store.get()])?;
    let store_form = HeapRootedWord::new(ctx, store_form)?;
    let access_form = form(ctx, runtime, access, &[byte.get(), inner.access_form.get()])?;
    let mut temporary_variables = vec![byte.get()];
    temporary_variables.extend(words(&inner.temporary_variables));
    let mut value_forms = vec![byte_specifier.get()];
    value_forms.extend(words(&inner.value_forms));
    Ok(SetfExpansion {
        temporary_variables,
        value_forms,
        store_variables: vec![store.get()],
        store_form: store_form.get(),
        access_form,
    })
}

fn ldb_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    remaining: usize,
) -> Result<SetfExpansion> {
    byte_place(ctx, runtime, registry, arguments, remaining, "LDB", "DPB")
}

fn mask_field_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    remaining: usize,
) -> Result<SetfExpansion> {
    byte_place(
        ctx,
        runtime,
        registry,
        arguments,
        remaining,
        "MASK-FIELD",
        "DEPOSIT-FIELD",
    )
}

/// `(getf place indicator [default])`. The default is evaluated in its turn,
/// and only a read of the place uses its value.
fn getf_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    remaining: usize,
) -> Result<SetfExpansion> {
    let (place, options) = arguments.split_first().ok_or(ObjectError::TypeError)?;
    if !(1..=2).contains(&options.len()) {
        return Err(ObjectError::TypeError);
    }
    let inner = inner_place(ctx, runtime, registry, place, remaining)?.with_one_store()?;
    let option_variables = fresh_temporaries(ctx, runtime, options.len())?;
    let indicator = option_variables.first().ok_or(ObjectError::TypeError)?;
    let store = fresh_root(ctx, runtime)?;
    let plist = form(
        ctx,
        runtime,
        "NCL-EXT::GETF-SET",
        &[inner.access_form.get(), indicator.get(), store.get()],
    )?;
    let stored = store_inner(ctx, runtime, place, &inner, plist)?;
    let store_form = sequence(ctx, runtime, &[stored.get(), store.get()])?;
    let store_form = HeapRootedWord::new(ctx, store_form)?;
    let mut access = vec![inner.access_form.get()];
    access.extend(words(&option_variables));
    let access_form = form(ctx, runtime, "GETF", &access)?;
    let mut temporary_variables = words(&inner.temporary_variables);
    temporary_variables.extend(words(&option_variables));
    let mut value_forms = words(&inner.value_forms);
    value_forms.extend(words(options));
    Ok(SetfExpansion {
        temporary_variables,
        value_forms,
        store_variables: vec![store.get()],
        store_form: store_form.get(),
        access_form,
    })
}

/// `(values place*)`: one store variable for each place. A place that itself
/// takes several values gets `NIL` for all but the first.
fn values_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    registry: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    remaining: usize,
) -> Result<SetfExpansion> {
    let stores = fresh_temporaries(ctx, runtime, arguments.len())?;
    let mut places = Vec::with_capacity(arguments.len());
    let mut store_forms = Vec::with_capacity(arguments.len() + 1);
    for (place, store) in arguments.iter().zip(&stores) {
        let inner = inner_place(ctx, runtime, registry, place, remaining)?;
        store_forms.push(store_inner(ctx, runtime, place, &inner, store.get())?);
        places.push(inner);
    }
    let result = stored_values(ctx, runtime, &stores)?;
    store_forms.push(HeapRootedWord::new(ctx, result)?);
    let store_form = sequence(ctx, runtime, &words(&store_forms))?;
    let store_form = HeapRootedWord::new(ctx, store_form)?;
    let accesses = places
        .iter()
        .map(|inner| inner.access_form.get())
        .collect::<Vec<_>>();
    let access_form = form(ctx, runtime, "VALUES", &accesses)?;
    Ok(SetfExpansion {
        temporary_variables: places
            .iter()
            .flat_map(|inner| words(&inner.temporary_variables))
            .collect(),
        value_forms: places
            .iter()
            .flat_map(|inner| words(&inner.value_forms))
            .collect(),
        store_variables: words(&stores),
        store_form: store_form.get(),
        access_form,
    })
}

/// `(apply #'name argument* list)`: the store applies the function
/// `(setf name)` to the new value and the same arguments.
fn apply_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _: PlaceRegistry<'_>,
    arguments: &[HeapRootedWord],
    _: usize,
) -> Result<SetfExpansion> {
    let (function, arguments) = arguments.split_first().ok_or(ObjectError::TypeError)?;
    if arguments.is_empty() {
        return Err(ObjectError::TypeError);
    }
    let setter = setf_function_form(ctx, runtime, function)?;
    let temporaries = fresh_temporaries(ctx, runtime, arguments.len())?;
    let store = fresh_root(ctx, runtime)?;
    let mut call = vec![setter.get(), store.get()];
    call.extend(words(&temporaries));
    let store_form = form(ctx, runtime, "APPLY", &call)?;
    let store_form = HeapRootedWord::new(ctx, store_form)?;
    let mut access = vec![function.get()];
    access.extend(words(&temporaries));
    let access_form = form(ctx, runtime, "APPLY", &access)?;
    Ok(SetfExpansion {
        temporary_variables: words(&temporaries),
        value_forms: words(arguments),
        store_variables: vec![store.get()],
        store_form: store_form.get(),
        access_form,
    })
}

/// `#'(setf name)` for the form `#'name`.
fn setf_function_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: &HeapRootedWord,
) -> Result<HeapRootedWord> {
    let parts = elements(ctx, function.get())?;
    let [operator, name] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let operator = HeapRootedWord::new(ctx, *operator)?;
    let name = HeapRootedWord::new(ctx, *name)?;
    if symbol(ctx, runtime, "FUNCTION")? != operator.get() {
        return Err(ObjectError::TypeError);
    }
    symbol_name(ctx, name.get())?;
    let setf = symbol(ctx, runtime, "SETF")?;
    let setf_name = list(ctx, runtime, &[setf, name.get()])?;
    let setter = form(ctx, runtime, "FUNCTION", &[setf_name])?;
    HeapRootedWord::new(ctx, setter)
}

#[cfg(test)]
#[path = "setf_nested_tests.rs"]
mod tests;
