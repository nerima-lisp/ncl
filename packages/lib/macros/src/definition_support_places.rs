//! Generalized places for definition accessors and GET.
use super::{ObjectError, Runtime, ThreadContext, Word, list, symbol};
use crate::setf_places::fresh_temporaries;
use ncl_object::HeapRootedWord;

fn place_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, args, |ctx, args| {
        let value = args.first().copied().ok_or(ObjectError::TypeError)?;
        let operator = symbol(ctx, runtime, operator)?;
        list(ctx, runtime, &[operator, *value])
    })
}

fn definition_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    accessor: &str,
    setter: &str,
    optional_second_argument: bool,
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    if args.len() != 1 && !(optional_second_argument && args.len() == 2) {
        return Err(ObjectError::TypeError);
    }
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let temporaries = fresh_temporaries(ctx, runtime, roots.len())?;
        let first = temporaries.first().ok_or(ObjectError::TypeError)?;
        let mut setter = symbol(ctx, runtime, setter)?;
        ncl_object::with_root(ctx, &mut setter, |ctx, setter| {
            let mut variable = symbol(ctx, runtime, "NCL::STORE")?;
            ncl_object::with_root(ctx, &mut variable, |ctx, variable| {
                let mut store_form = list(ctx, runtime, &[*setter, first.get(), *variable])?;
                ncl_object::with_root(ctx, &mut store_form, |ctx, store_form| {
                    let access_form = place_form(ctx, runtime, accessor, &[first.get()])?;
                    Ok(ncl_object::SetfExpansion {
                        temporary_variables: temporaries.iter().map(HeapRootedWord::get).collect(),
                        value_forms: roots.iter().map(|value| **value).collect(),
                        store_variables: vec![*variable],
                        store_form: *store_form,
                        access_form,
                    })
                })
            })
        })
    })
}

pub(super) fn fdefinition_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    definition_place(
        ctx,
        runtime,
        args,
        "FDEFINITION",
        "NCL-EXT::FDEFINITION-SET",
        false,
    )
}

pub(super) fn symbol_function_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    definition_place(
        ctx,
        runtime,
        args,
        "SYMBOL-FUNCTION",
        "NCL-EXT::SYMBOL-FUNCTION-SET",
        false,
    )
}

pub(super) fn macro_function_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    definition_place(
        ctx,
        runtime,
        args,
        "MACRO-FUNCTION",
        "NCL-EXT::MACRO-FUNCTION-SET",
        true,
    )
}

pub(super) fn compiler_macro_function_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    definition_place(
        ctx,
        runtime,
        args,
        "COMPILER-MACRO-FUNCTION",
        "NCL-EXT::COMPILER-MACRO-FUNCTION-SET",
        true,
    )
}

pub(super) fn get_place(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<ncl_object::SetfExpansion, ObjectError> {
    if !(2..=3).contains(&args.len()) {
        return Err(ObjectError::TypeError);
    }
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let mut store = symbol(ctx, runtime, "NCL-EXT::GET-SET")?;
        ncl_object::with_root(ctx, &mut store, |ctx, store| {
            let mut variable = symbol(ctx, runtime, "NCL::STORE")?;
            ncl_object::with_root(ctx, &mut variable, |ctx, variable| {
                let temporaries = fresh_temporaries(ctx, runtime, roots.len())?;
                // The default, when present, is evaluated once in order but
                // takes no part in the store.
                let [first, second, ..] = temporaries.as_slice() else {
                    return Err(ObjectError::TypeError);
                };
                let mut store_form = list(
                    ctx,
                    runtime,
                    &[*store, first.get(), second.get(), *variable],
                )?;
                ncl_object::with_root(ctx, &mut store_form, |ctx, store_form| {
                    let mut get = symbol(ctx, runtime, "GET")?;
                    ncl_object::with_root(ctx, &mut get, |ctx, get| {
                        let mut access_elements = vec![*get];
                        access_elements.extend(temporaries.iter().map(HeapRootedWord::get));
                        let access_form = list(ctx, runtime, &access_elements)?;
                        Ok(ncl_object::SetfExpansion {
                            temporary_variables: temporaries
                                .iter()
                                .map(HeapRootedWord::get)
                                .collect(),
                            value_forms: roots.iter().map(|value| **value).collect(),
                            store_variables: vec![*variable],
                            store_form: *store_form,
                            access_form,
                        })
                    })
                })
            })
        })
    })
}
