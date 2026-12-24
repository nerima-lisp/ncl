use ncl_object::{HeapRootedWord, HeapRootedWords, ObjectError, Runtime, ThreadContext, Word};

use crate::form::{list, symbol};

use super::deftype_lambda_list::deftype_lambda_list;
use super::{
    DEFTYPE_PROPERTY, MacroParameters, block_expander_lambda, ensure_form_operator, ensure_symbol,
    form_elements, property_definition, required,
};

pub(super) fn deftype(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    let parts = HeapRootedWords::new(ctx, &parts)?;
    let words = parts
        .as_slice()
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    ensure_form_operator(ctx, runtime, &words, "DEFTYPE")?;
    let [_, name, lambda_list, body @ ..] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    ensure_symbol(ctx, name.get())?;
    let lambda_list = deftype_lambda_list(ctx, runtime, lambda_list.get())?;
    let lambda = block_expander_lambda(
        ctx,
        runtime,
        name.get(),
        lambda_list,
        body,
        MacroParameters::Form,
    )?;
    let lambda = HeapRootedWord::new(ctx, lambda)?;
    let function_symbol = symbol(ctx, runtime, "FUNCTION")?;
    let function = list(ctx, runtime, &[function_symbol, lambda.get()])?;
    property_definition(ctx, runtime, name.get(), DEFTYPE_PROPERTY, function)
}
