//! Invoking user-installed reader macro functions.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, make_string};

use crate::call::{call_common_lisp, call_designator};
use crate::error::ReadError;
use crate::input::{CharSource, LispStreamSource};

/// Call `function` with a stream positioned at `source`, then `arguments`.
///
/// Returns `None` when the function returned no values. A source that is not a
/// Lisp stream is lent to the function as a string input stream, and whatever
/// the function left unread is pushed back.
pub fn call_macro_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    function: Word,
    arguments: &[Word],
) -> Result<Option<Word>, ReadError> {
    if let Some(stream) = source.stream() {
        return call_with_stream(ctx, runtime, function, stream, arguments);
    }
    let function = HeapRootedWord::new(ctx, function)?;
    let mut rest = Vec::new();
    while let Some(ch) = source.read_char(ctx, runtime)? {
        rest.push(ch);
    }
    let string = make_string(ctx, runtime, &rest)?;
    let stream = call_common_lisp(ctx, runtime, "MAKE-STRING-INPUT-STREAM", &[string])?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let value = call_with_stream(ctx, runtime, function.get(), stream.get(), arguments)?;
    let value = value
        .map(|value| HeapRootedWord::new(ctx, value))
        .transpose()?;
    let mut remaining = LispStreamSource::new(ctx, stream.get())?;
    let mut unread = Vec::new();
    while let Some(ch) = remaining.read_char(ctx, runtime)? {
        unread.push(ch);
    }
    for ch in unread.into_iter().rev() {
        source.unread_char(ch);
    }
    Ok(value.map(|value| value.get()))
}

fn call_with_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    stream: Word,
    arguments: &[Word],
) -> Result<Option<Word>, ReadError> {
    let mut words = vec![stream];
    words.extend_from_slice(arguments);
    call_designator(ctx, runtime, function, &words)
}
