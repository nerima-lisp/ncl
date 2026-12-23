//! The dispatch macros that take a numeric argument.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word};

use super::array::read_array;
use super::user::{call_sub_function, read_label_number, user_sub_function};
use super::vector::{read_bit_vector, read_vector, sized_length};
use super::{read_radix, skip_object};
use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{ReadOptions, ReaderLabels, read_form};

/// Handle `#` followed by a numeric argument, starting at its first digit `sub`.
pub(super) fn read_numeric_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    sub: char,
) -> Result<Option<Word>, ReadError> {
    source.unread_char(sub);
    let number = match read_label_number(ctx, runtime, source) {
        Ok(number) => number,
        Err(error) => {
            if matches!(source.peek_char(ctx, runtime)?, Some('a' | 'A'))
                && crate::reader::is_read_suppressed(ctx, runtime, opts)?
            {
                source.read_char(ctx, runtime)?;
                return read_array(ctx, runtime, source, opts, rt, labels, 0).map(Some);
            }
            return Err(error);
        }
    };
    let next = source.peek_char(ctx, runtime)?;
    if let Some(next) = next
        && let Some(function) = user_sub_function(ctx, rt, next)?
    {
        let function = HeapRootedWord::new(ctx, function)?;
        source.read_char(ctx, runtime)?;
        let number = Word::fixnum(number);
        return call_sub_function(ctx, runtime, source, function.get(), next, number);
    }
    match next {
        Some('=') => {
            source.read_char(ctx, runtime)?;
            read_label(ctx, runtime, source, opts, rt, labels, number)
        }
        Some('#') => {
            source.read_char(ctx, runtime)?;
            if crate::reader::is_read_suppressed(ctx, runtime, opts)? {
                return Ok(Some(Word::NIL));
            }
            read_label_ref(labels, number)
        }
        Some('r' | 'R') => {
            source.read_char(ctx, runtime)?;
            if crate::reader::is_read_suppressed(ctx, runtime, opts)? {
                return skip_object(ctx, runtime, source, opts, rt, labels, 'r').map(Some);
            }
            let base = u32::try_from(number)
                .map_err(|_| ReadError::InvalidNumber("radix out of range".to_owned()))?;
            read_radix(ctx, runtime, source, base).map(Some)
        }
        Some('a' | 'A') => {
            source.read_char(ctx, runtime)?;
            read_array(ctx, runtime, source, opts, rt, labels, number).map(Some)
        }
        Some('(') => {
            source.read_char(ctx, runtime)?;
            let length = sized_length(number)?;
            read_vector(ctx, runtime, source, opts, rt, labels, Some(length)).map(Some)
        }
        Some('*') => {
            source.read_char(ctx, runtime)?;
            let length = sized_length(number)?;
            read_bit_vector(ctx, runtime, source, opts, rt, Some(length)).map(Some)
        }
        Some(_) | None => Err(ReadError::InvalidNumber(
            "expected '=', '#', or 'r' after a radix or label number".to_owned(),
        )),
    }
}

/// Read a `#n=` label definition and store the form for `#n#` references.
fn read_label(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    label: i64,
) -> Result<Option<Word>, ReadError> {
    let form = read_form(ctx, runtime, source, opts, rt, labels)?;
    let Some(form) = form else {
        return Err(ReadError::UnexpectedEof);
    };
    let rooted_form = HeapRootedWord::new(ctx, form)?;
    labels.insert(label, rooted_form);
    Ok(Some(form))
}

/// Read a `#n#` reference to a previously read labelled form.
fn read_label_ref(labels: &ReaderLabels, label: i64) -> Result<Option<Word>, ReadError> {
    labels
        .get(&label)
        .map(|value| Some(value.get()))
        .ok_or_else(|| ReadError::InvalidNumber(format!("undefined label #{label}")))
}
