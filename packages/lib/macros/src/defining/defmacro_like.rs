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
    let parts = form_elements(ctx, required(args, 0)?)?;
    ncl_object::with_roots(ctx, &parts, |ctx, parts| {
        let words = parts.iter().map(|value| **value).collect::<Vec<_>>();
        ensure_form_operator(
            ctx,
            runtime,
            &words,
            if accessor == "MACRO-FUNCTION" {
                "DEFMACRO"
            } else {
                "DEFINE-COMPILER-MACRO"
            },
        )?;
        let name_root = parts.get(1).ok_or(ObjectError::TypeError)?;
        let name = name_root.get();
        let compiler_macro = accessor == "COMPILER-MACRO-FUNCTION";
        let block_name = if compiler_macro && name.is_cons() {
            let names = form_elements(ctx, name)?;
            let names = HeapRootedWords::new(ctx, &names)?;
            let setf = symbol(ctx, runtime, "SETF")?;
            let [operator, base] = names.as_slice() else {
                return Err(ObjectError::TypeError);
            };
            if operator.get() != setf {
                return Err(ObjectError::TypeError);
            }
            ensure_symbol(ctx, base.get())?;
            HeapRootedWord::new(ctx, base.get())?
        } else {
            ensure_symbol(ctx, name)?;
            HeapRootedWord::new(ctx, name)?
        };
        // Unlike an ordinary lambda list (`ensure_list`, used by `defun`), a
        // macro lambda list may end in a dotted tail (an implicit `&rest`),
        // so it is not required to be a proper list here.
        let lambda_list = parts.get(2).ok_or(ObjectError::TypeError)?.get();
        let body = parts
            .get(3..)
            .ok_or(ObjectError::TypeError)?
            .iter()
            .map(|root| root.get())
            .collect::<Vec<_>>();
        let body = HeapRootedWords::new(ctx, &body)?;
        let lambda = block_expander_lambda(
            ctx,
            runtime,
            block_name.get(),
            lambda_list,
            body.as_slice(),
            if compiler_macro {
                MacroParameters::CompilerMacro
            } else {
                MacroParameters::FormAndEnvironment
            },
        )?;
        finish_function_definition(ctx, runtime, name_root.get(), accessor, lambda)
    })
}

#[cfg(test)]
#[path = "defmacro_like_tests.rs"]
mod tests;
