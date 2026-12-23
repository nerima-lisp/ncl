//! Calls from the reader back into Lisp.

use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, FunctionObject,
    HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime, Symbol, ThreadContext, Word,
    classify_object,
};

use crate::error::ReadError;
use crate::token::intern_common_lisp;

/// Call the function designator `function`, returning its primary value, or
/// `None` when it returned no values.
pub fn call_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    arguments: &[Word],
) -> Result<Option<Word>, ReadError> {
    let designator = if matches!(classify_object(ctx, function), ObjectRef::Symbol(_)) {
        FunctionDesignator::Symbol(Symbol::from_word(function))
    } else {
        FunctionDesignator::Function(
            FunctionObject::try_from(function).map_err(|_| ObjectError::UndefinedFunction)?,
        )
    };
    let mut values = MultipleValues::default();
    let value = BuiltinFunctionCaller.call_function(
        ctx,
        runtime,
        designator,
        FunctionArguments::new(arguments),
        &mut values,
    )?;
    Ok((!values.is_explicit() || !values.as_slice().is_empty()).then_some(value))
}

/// Call the `COMMON-LISP` function `name` and return its primary value.
pub fn call_common_lisp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ReadError> {
    let arguments = arguments
        .iter()
        .map(|&argument| HeapRootedWord::new(ctx, argument))
        .collect::<Result<Vec<_>, _>>()?;
    let symbol = intern_common_lisp(ctx, runtime, name)?;
    let arguments = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    call_designator(ctx, runtime, symbol, &arguments).map(|value| value.unwrap_or(Word::NIL))
}
