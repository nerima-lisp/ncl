use ncl_object::{ObjectError, Runtime, ThreadContext, Word};
use ncl_types::declaration_names::check_type_name;

use crate::form::{list, symbol};

use super::deftype_lambda_list::deftype_lambda_list;
use super::macro_definition::{MacroParameters, macro_function_lambda};
use super::{
    DEFTYPE_PROPERTY, ensure_form_operator, ensure_symbol, form_elements, property_definition,
    required,
};

pub(super) fn deftype(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    ncl_object::with_roots(ctx, &parts, |ctx, parts| {
        if let Some(name) = parts.get(1) {
            check_type_name(ctx, runtime, **name)?;
        }
        let parts = parts.iter().map(|value| **value).collect::<Vec<_>>();
        ensure_form_operator(ctx, runtime, &parts, "DEFTYPE")?;
        let name = ensure_symbol(ctx, required(&parts, 1)?)?;
        let lambda_list = required(&parts, 2)?;
        let body = parts.get(3..).ok_or(ObjectError::TypeError)?;
        deftype_definition(ctx, runtime, name, lambda_list, body)
    })
}

fn deftype_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    lambda_list: Word,
    body: &[Word],
) -> Result<Word, ObjectError> {
    let mut inputs = vec![name, lambda_list];
    inputs.extend_from_slice(body);
    ncl_object::with_roots(ctx, &inputs, |ctx, roots| {
        let [name, lambda_list, body @ ..] = roots else {
            return Err(ObjectError::TypeError);
        };
        let mut lambda_list = deftype_lambda_list(ctx, runtime, lambda_list.get())?;
        ncl_object::with_root(ctx, &mut lambda_list, |ctx, lambda_list| {
            let mut block_symbol = symbol(ctx, runtime, "BLOCK")?;
            ncl_object::with_root(ctx, &mut block_symbol, |ctx, block_symbol| {
                let mut block_parts = vec![*block_symbol, name.get()];
                block_parts.extend(body.iter().map(|form| form.get()));
                let mut block = list(ctx, runtime, &block_parts)?;
                ncl_object::with_root(ctx, &mut block, |ctx, block| {
                    let function_body = [*block];
                    let mut lambda = macro_function_lambda(
                        ctx,
                        runtime,
                        name.get(),
                        lambda_list.get(),
                        &function_body,
                        MacroParameters::Form,
                    )?;
                    ncl_object::with_root(ctx, &mut lambda, |ctx, lambda| {
                        let mut function_symbol = symbol(ctx, runtime, "FUNCTION")?;
                        ncl_object::with_root(ctx, &mut function_symbol, |ctx, function_symbol| {
                            let mut function = list(ctx, runtime, &[*function_symbol, *lambda])?;
                            ncl_object::with_root(ctx, &mut function, |ctx, function| {
                                property_definition(
                                    ctx,
                                    runtime,
                                    name.get(),
                                    DEFTYPE_PROPERTY,
                                    *function,
                                )
                            })
                        })
                    })
                })
            })
        })
    })
}
