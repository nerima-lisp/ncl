//! Generalized places for definition accessors and GET.
use super::{ObjectError, Runtime, ThreadContext, Word, list, symbol};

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
        let mut temporary_roots = Vec::with_capacity(roots.len());
        for _ in roots {
            let temporary = crate::fresh_symbol(ctx, runtime)?;
            temporary_roots.push(ncl_object::HeapRootedWord::new(ctx, temporary)?);
        }
        let temporary_variables = temporary_roots
            .iter()
            .map(ncl_object::HeapRootedWord::get)
            .collect::<Vec<_>>();
        ncl_object::with_roots(ctx, &temporary_variables, |ctx, temporaries| {
            let first_temporary = temporaries.first().ok_or(ObjectError::TypeError)?.get();
            let mut setter = symbol(ctx, runtime, setter)?;
            ncl_object::with_root(ctx, &mut setter, |ctx, setter| {
                let mut variable = symbol(ctx, runtime, "NCL::STORE")?;
                ncl_object::with_root(ctx, &mut variable, |ctx, variable| {
                    let mut store_form =
                        list(ctx, runtime, &[*setter, first_temporary, *variable])?;
                    ncl_object::with_root(ctx, &mut store_form, |ctx, store_form| {
                        let access_form = place_form(ctx, runtime, accessor, &[first_temporary])?;
                        Ok(ncl_object::SetfExpansion {
                            temporary_variables: temporaries.iter().map(|value| **value).collect(),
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
    if args.len() != 2 {
        return Err(ObjectError::TypeError);
    }
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let mut store = symbol(ctx, runtime, "NCL-EXT::GET-SET")?;
        ncl_object::with_root(ctx, &mut store, |ctx, store| {
            let mut variable = symbol(ctx, runtime, "NCL::STORE")?;
            ncl_object::with_root(ctx, &mut variable, |ctx, variable| {
                let temporary_variables = roots
                    .iter()
                    .map(|_| crate::fresh_symbol(ctx, runtime))
                    .collect::<Result<Vec<_>, _>>()?;
                ncl_object::with_roots(ctx, &temporary_variables, |ctx, temporaries| {
                    let first = temporaries[0].get(); // check-added-lines: allow(index) args has two inputs and creates two temporaries.
                    let second = temporaries[1].get(); // check-added-lines: allow(index) args has two inputs and creates two temporaries.
                    let mut store_form = list(ctx, runtime, &[*store, first, second, *variable])?;
                    ncl_object::with_root(ctx, &mut store_form, |ctx, store_form| {
                        let mut get = symbol(ctx, runtime, "GET")?;
                        ncl_object::with_root(ctx, &mut get, |ctx, get| {
                            let access_form = list(ctx, runtime, &[*get, first, second])?;
                            Ok(ncl_object::SetfExpansion {
                                temporary_variables: temporaries
                                    .iter()
                                    .map(|value| **value)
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
    })
}
