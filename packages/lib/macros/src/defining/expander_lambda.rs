//! Expander lambdas whose body runs inside a block of the expander's name.

use ncl_object::{HeapRootedWord, HeapRootedWords, ObjectError, Runtime, ThreadContext, Word};

use super::{MacroParameters, lambda_body_prefix, macro_function_lambda};
use crate::form::{elements, list, symbol};

/// Build `(lambda (whole environment) ...)` for a named expander whose body
/// runs inside a block of its name, after the body's declarations.
pub(super) fn block_expander_lambda(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    lambda_list: Word,
    body: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let name = HeapRootedWord::new(ctx, name)?;
    let lambda_list = HeapRootedWord::new(ctx, lambda_list)?;
    let prefix = lambda_body_prefix(ctx, runtime, body)?;
    let (prefix, forms) = body.split_at(prefix.len());
    let block_symbol = symbol(ctx, runtime, "BLOCK")?;
    let mut block_parts = vec![block_symbol, name.get()];
    block_parts.extend(forms.iter().map(HeapRootedWord::get));
    let block = list(ctx, runtime, &block_parts)?;
    let block = HeapRootedWord::new(ctx, block)?;
    let mut body = prefix.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    body.push(block.get());
    macro_function_lambda(
        ctx,
        runtime,
        name.get(),
        lambda_list.get(),
        &body,
        MacroParameters::FormAndEnvironment,
    )
}

/// The expander lambda of a `macrolet` definition `(name lambda-list . body)`.
pub fn local_macro_lambda(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    lambda_list: Word,
    body: Word,
) -> Result<Word, ObjectError> {
    let name = HeapRootedWord::new(ctx, name)?;
    let lambda_list = HeapRootedWord::new(ctx, lambda_list)?;
    let body = elements(ctx, body)?;
    let body = HeapRootedWords::new(ctx, &body)?;
    block_expander_lambda(ctx, runtime, name.get(), lambda_list.get(), body.as_slice())
}
