//! Calls into the NCL-GRAY protocol for user-defined stream instances.

use super::{
    ObjectError, ObjectRef, Package, Peeked, Runtime, Stream, ThreadContext, Word, classify_object,
};
use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, MultipleValues,
    with_roots,
};

/// Whether `stream` is a standard object, which only the Gray protocol can operate.
pub fn is_gray(ctx: &ThreadContext, stream: Stream) -> bool {
    matches!(classify_object(ctx, stream.into()), ObjectRef::Instance(_))
}

/// Call the NCL-GRAY generic function `name` with `arguments`.
pub fn call_gray(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    // Interning can collect, so the arguments stay rooted across it.
    with_roots(ctx, arguments, |ctx, roots| {
        let package = runtime.ensure_package(ctx, "NCL-GRAY")?;
        let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
        let designator = FunctionDesignator::try_from_word(ctx, symbol)
            .map_err(|_| ObjectError::UndefinedFunction)?;
        let arguments = roots.iter().map(|root| **root).collect::<Vec<_>>();
        BuiltinFunctionCaller.call_function(
            ctx,
            runtime,
            designator,
            FunctionArguments::new(&arguments),
            &mut MultipleValues::new(),
        )
    })
}

/// Translate the `:EOF` marker that Gray input functions return.
pub fn gray_input(ctx: &ThreadContext, value: Word) -> Peeked {
    let end = matches!(classify_object(ctx, value), ObjectRef::Symbol(_))
        && value != Word::NIL
        && crate::file::symbol_text(ctx, value).is_ok_and(|name| name == "EOF");
    if end {
        Peeked::Eof
    } else {
        Peeked::Unit(value)
    }
}
