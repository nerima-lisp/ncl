use super::{
    DEFINITION_PROPERTY, MacroParameters, block_expander_lambda, ensure_form_operator,
    ensure_symbol, form_elements, list, property_definition, required, symbol,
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
    let [_, name, lambda_list, body @ ..] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    ensure_symbol(ctx, name.get())?;
    let lambda = block_expander_lambda(
        ctx,
        runtime,
        name.get(),
        lambda_list.get(),
        body,
        MacroParameters::FormAndEnvironment,
    )?;
    let lambda = HeapRootedWord::new(ctx, lambda)?;
    let function_symbol = symbol(ctx, runtime, "FUNCTION")?;
    let function = list(ctx, runtime, &[function_symbol, lambda.get()])?;
    property_definition(ctx, runtime, name.get(), DEFINITION_PROPERTY, function)
}
