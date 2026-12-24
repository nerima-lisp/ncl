//! The dispatch macros that take a numeric argument.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word};

use super::array::read_array;
use super::labels::{read_label, read_label_ref};
use super::read_radix;
use super::suppressed::skip_dispatch;
use super::user::{call_sub_function, read_label_number, user_sub_function};
use super::vector::{read_bit_vector, read_vector, sized_length};
use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{Datum, ReadOptions, ReaderLabels, is_read_suppressed};

/// Handle `#` followed by a numeric argument, at the argument's first digit.
pub(super) fn read_numeric_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Option<Datum>, ReadError> {
    let number = match read_label_number(ctx, runtime, source) {
        Err(ReadError::NumberOutOfRange) => None,
        number => Some(number?),
    };
    let sub = source
        .read_char(ctx, runtime)?
        .ok_or_else(unexpected_sub_character)?;
    if let Some(function) = user_sub_function(ctx, rt, sub)? {
        let number = Word::fixnum(number.ok_or(ReadError::NumberOutOfRange)?);
        return call_sub_function(ctx, runtime, source, function, sub, number)
            .map(|form| form.map(Datum::delimited));
    }
    if is_read_suppressed(ctx, runtime, opts)? {
        skip_dispatch(ctx, runtime, source, opts, rt, labels, sub)?;
        return Ok(Some(Datum::delimited(Word::NIL)));
    }
    let number = number.ok_or(ReadError::NumberOutOfRange)?;
    let form = match sub {
        '=' => read_label(ctx, runtime, source, opts, rt, labels, number)?,
        '#' => read_label_ref(ctx, runtime, labels, number)?,
        'r' | 'R' => {
            let base = u32::try_from(number)
                .map_err(|_| ReadError::InvalidNumber("radix out of range".to_owned()))?;
            read_radix(ctx, runtime, source, rt, base)?
        }
        'a' | 'A' => read_array(ctx, runtime, source, opts, rt, labels, number)?,
        '(' => {
            let length = sized_length(number)?;
            read_vector(ctx, runtime, source, opts, rt, labels, Some(length))?
        }
        '*' => {
            let length = sized_length(number)?;
            read_bit_vector(ctx, runtime, source, opts, rt, Some(length))?
        }
        // check-added-lines: allow(wildcard) any other character is undefined after a number
        _ => return Err(unexpected_sub_character()),
    };
    Ok(Some(Datum::delimited(form)))
}

fn unexpected_sub_character() -> ReadError {
    ReadError::InvalidNumber("expected '=', '#', or 'r' after a radix or label number".to_owned())
}
