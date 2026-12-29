//! Calls into the NCL-GRAY protocol for user-defined stream instances.

use super::{
    ObjectError, ObjectRef, Package, Peeked, Runtime, Stream, ThreadContext, Word, classify_object,
};
use ncl_object::{
    BuiltinFunctionCaller, FunctionArguments, FunctionCaller, FunctionDesignator, MultipleValues,
    with_root, with_roots,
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
    call_gray_values(ctx, runtime, name, arguments, &mut MultipleValues::new())
}

/// Call the NCL-GRAY generic function `name`, keeping every value it returns in `values`.
pub fn call_gray_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // Loading the protocol and interning can collect, so the arguments stay rooted across them.
    with_roots(ctx, arguments, |ctx, roots| {
        runtime.load_gray_protocol(ctx)?;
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
            values,
        )
    })
}

/// Whether the standard object `stream` belongs to the Gray stream classes.
///
/// This does not load the protocol: without its classes the answer is no.
pub fn is_gray_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
) -> Result<bool, ObjectError> {
    Ok(!runtime.gray_protocol_unloaded()
        && call_gray(ctx, runtime, "%STREAMP", &[stream])? != Word::NIL)
}

/// Whether the Gray stream `stream` supports `direction`, `"INPUT"` or `"OUTPUT"`.
pub fn gray_direction_matches(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    direction: &str,
) -> Result<bool, ObjectError> {
    let mut stream = stream;
    with_root(ctx, &mut stream, |ctx, stream| {
        if !is_gray_stream(ctx, runtime, *stream)? {
            return Err(ObjectError::TypeError);
        }
        let name = format!("%{direction}-STREAM-P");
        Ok(call_gray(ctx, runtime, &name, &[*stream])? != Word::NIL)
    })
}

/// Translate the `:EOF` marker that Gray input functions return.
pub fn gray_input(ctx: &ThreadContext, value: Word) -> Peeked {
    if value == Word::NIL {
        return Peeked::Unavailable;
    }
    let end = matches!(classify_object(ctx, value), ObjectRef::Symbol(_))
        && crate::file::symbol_text(ctx, value).is_ok_and(|name| name == "EOF");
    if end {
        Peeked::Eof
    } else {
        Peeked::Unit(value)
    }
}
