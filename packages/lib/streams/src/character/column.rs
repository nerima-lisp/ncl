//! The output column of a stream, which the pretty printer starts its first
//! line at.

use super::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, Stream, StreamKind, ThreadContext, Word,
    call_gray, each_sink, is_gray, kind_of, stream_or_default,
};
use ncl_streams::stream_state;

/// The characters written to a string output stream since its last newline.
fn string_output_column(ctx: &ThreadContext, stream: Stream) -> Result<usize, ObjectError> {
    super::string_buffer::column(ctx, stream_state(ctx, stream)?)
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
