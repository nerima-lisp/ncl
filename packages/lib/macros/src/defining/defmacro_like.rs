//! Shared expansion for DEFMACRO and DEFINE-COMPILER-MACRO.
use super::{
    HeapRootedWord, HeapRootedWords, MacroParameters, ObjectError, Runtime, ThreadContext, Word,
    block_expander_lambda, ensure_form_operator, ensure_symbol, finish_function_definition,
    form_elements, required, symbol,
};

pub(super) fn defmacro_like(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
    accessor: &str,
) -> Result<Word, ObjectError> {
    let (operator, parameters) = if accessor == "MACRO-FUNCTION" {
        ("DEFMACRO", MacroParameters::FormAndEnvironment)
    } else {
        ("DEFINE-COMPILER-MACRO", MacroParameters::CompilerMacro)
    };
    let parts = form_elements(ctx, required(args, 0)?)?;
    let parts = HeapRootedWords::new(ctx, &parts)?;
    let words = parts.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    ensure_form_operator(ctx, runtime, &words, operator)?;
    // Unlike an ordinary lambda list (`ensure_list`, used by `defun`), a
    // macro lambda list may end in a dotted tail (an implicit `&rest`),
    // so it is not required to be a proper list here.
    let [_, name, lambda_list, body @ ..] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let block_name = if parameters == MacroParameters::CompilerMacro && name.get().is_cons() {
        let names = form_elements(ctx, name.get())?;
        let names = HeapRootedWords::new(ctx, &names)?;
        let setf = symbol(ctx, runtime, "SETF")?;
        let [place_operator, base] = names.as_slice() else {
            return Err(ObjectError::TypeError);
        };
        if place_operator.get() != setf {
            return Err(ObjectError::TypeError);
        }
        base.get()
    } else {
        name.get()
    };
    ensure_symbol(ctx, block_name)?;
    let lambda = block_expander_lambda(
        ctx,
        runtime,
        block_name,
        lambda_list.get(),
        body,
        parameters,
    )?;
    finish_function_definition(ctx, runtime, name.get(), accessor, lambda)
}
