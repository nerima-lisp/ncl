use super::{
    DEFINITION_PROPERTY, ensure_form_operator, ensure_symbol, form_elements, lambda_body_prefix,
    list, macro_function_lambda, property_definition, required, symbol,
};
use ncl_object::{HeapRootedWord, HeapRootedWords, ObjectError, Runtime, ThreadContext, Word};

pub(super) fn define_setf_expander(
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
    ensure_form_operator(ctx, runtime, &words, "DEFINE-SETF-EXPANDER")?;
    let name = parts.get(1).ok_or(ObjectError::TypeError)?;
    ensure_symbol(ctx, name.get())?;
    let lambda_list = parts.get(2).ok_or(ObjectError::TypeError)?;
    let body = parts.as_slice().get(3..).ok_or(ObjectError::TypeError)?;
    let prefix = lambda_body_prefix(ctx, runtime, body)?;
    let (prefix, forms) = body.split_at(prefix.len());
    let block_symbol = symbol(ctx, runtime, "BLOCK")?;
    let mut block_parts = vec![block_symbol, name.get()];
    block_parts.extend(forms.iter().map(HeapRootedWord::get));
    let block = list(ctx, runtime, &block_parts)?;
    let block = HeapRootedWord::new(ctx, block)?;
    let mut body = prefix.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    body.push(block.get());
    let lambda = macro_function_lambda(ctx, runtime, name.get(), lambda_list.get(), &body)?;
    let lambda = HeapRootedWord::new(ctx, lambda)?;
    let function_symbol = symbol(ctx, runtime, "FUNCTION")?;
    let function = list(ctx, runtime, &[function_symbol, lambda.get()])?;
    property_definition(ctx, runtime, name.get(), DEFINITION_PROPERTY, function)
}
