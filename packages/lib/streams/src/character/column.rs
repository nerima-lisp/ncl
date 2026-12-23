//! The output column of a stream, which the pretty printer starts its first
//! line at.

use super::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, Stream, StreamKind, ThreadContext, Word,
    call_gray, car, cdr, each_sink, is_gray, kind_of, simple_vector_ref, stream_or_default,
};
use ncl_streams::stream_state;

/// The characters written to a string output stream since its last newline.
fn string_output_column(ctx: &ThreadContext, stream: Stream) -> Result<usize, ObjectError> {
    // Slot 2 holds the written characters, newest first.
    let mut output = simple_vector_ref(ctx, stream_state(ctx, stream)?, 2)?;
    let newline = Word::character(u32::from('\n'));
    let mut column = 0;
    while output != Word::NIL && car(ctx, output)? != newline {
        column += 1;
        output = cdr(ctx, output)?;
    }
    Ok(column)
}

/// `(NCL-EXT::%STREAM-COLUMN stream)`. The column of a stream that does not
/// track one is zero.
pub fn stream_column_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    let mut column = Word::fixnum(0);
    each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
        if is_gray(ctx, leaf) {
            let answer = call_gray(ctx, runtime, "STREAM-LINE-COLUMN", &[leaf.into()])?;
            if answer.as_fixnum().is_some() {
                column = answer;
            }
        } else if kind_of(ctx, leaf)? == StreamKind::StringOutput {
            let written = string_output_column(ctx, leaf)?;
            column = Word::fixnum(i64::try_from(written).map_err(|_| ObjectError::Layout)?);
        }
        Ok(())
    })?;
    Ok(column)
}
