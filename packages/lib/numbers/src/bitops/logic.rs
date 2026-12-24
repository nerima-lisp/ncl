//! Integer bit operations and byte manipulation.
//!
//! The callbacks in this module deliberately contain no symbol registration.  The
//! numbers registrar can install them alongside the other numeric callbacks.

#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the numeric builtin forwards mutable rooted words so garbage collection can update them"
)]

use ncl_object::{MultipleValues, ObjectError, Runtime, ThreadContext, Word};

use crate::arithmetic::{Integer, arbitrary_integer, arbitrary_integer_word, type_error};

fn fold_bits(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    init: i128,
    op: impl Fn(Integer, Integer) -> Integer,
) -> Result<Word, ObjectError> {
    let mut result = Integer::from_i128(init);
    for &arg in args {
        result = op(result, arbitrary_integer(ctx, arg)?);
    }
    arbitrary_integer_word(ctx, runtime, result)
}

pub fn logand(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    fold_bits(runtime, ctx, args, -1, |a, b| a & b)
}

pub fn logior(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    fold_bits(runtime, ctx, args, 0, |a, b| a | b)
}

pub fn logxor(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    fold_bits(runtime, ctx, args, 0, |a, b| a ^ b)
}

pub fn lognot(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(ctx, runtime, !arbitrary_integer(ctx, *value)?)
}

pub fn logeqv(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    fold_bits(runtime, ctx, args, -1, |a, b| !(a ^ b))
}

pub fn lognand(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        !(arbitrary_integer(ctx, *a)? & arbitrary_integer(ctx, *b)?),
    )
}

pub fn lognor(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        !(arbitrary_integer(ctx, *a)? | arbitrary_integer(ctx, *b)?),
    )
}

pub fn logandc1(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        !arbitrary_integer(ctx, *a)? & arbitrary_integer(ctx, *b)?,
    )
}

pub fn logandc2(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        arbitrary_integer(ctx, *a)? & !arbitrary_integer(ctx, *b)?,
    )
}

pub fn logorc1(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        !arbitrary_integer(ctx, *a)? | arbitrary_integer(ctx, *b)?,
    )
}

pub fn logorc2(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    arbitrary_integer_word(
        ctx,
        runtime,
        arbitrary_integer(ctx, *a)? | !arbitrary_integer(ctx, *b)?,
    )
}

pub fn logtest(
    _: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    let common = arbitrary_integer(ctx, *a)? & arbitrary_integer(ctx, *b)?;
    Ok(if common.is_zero() {
        Word::NIL
    } else {
        Word::TRUE
    })
}

pub fn logbitp(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [index_word, value] = args else {
        return Err(ObjectError::TypeError);
    };
    let index = arbitrary_integer(ctx, *index_word)?;
    if index.is_negative() {
        return Err(type_error(ctx, runtime, *index_word, "UNSIGNED-BYTE"));
    }
    let shifted = arbitrary_integer(ctx, *value)?
        .ash_by(&index.negate())
        .ok_or(ObjectError::Layout)?;
    Ok(if shifted.is_even() {
        Word::NIL
    } else {
        Word::TRUE
    })
}

pub fn logcount(
    _: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(Word::fixnum(arbitrary_integer(ctx, *value)?.bit_count()))
}

pub fn integer_length(
    _: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(Word::fixnum(arbitrary_integer(ctx, *value)?.bit_length()))
}

pub fn ash(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value, count] = args else {
        return Err(ObjectError::TypeError);
    };
    let value = arbitrary_integer(ctx, *value)?;
    let count = arbitrary_integer(ctx, *count)?;
    let result = value.ash_by(&count).ok_or(ObjectError::Layout)?;
    arbitrary_integer_word(ctx, runtime, result)
}

/// Encode a byte specification as `(position << 32) | size`.
pub fn byte(
    _: &Runtime,
    _: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [size, position] = args else {
        return Err(ObjectError::TypeError);
    };
    let size = u32::try_from(size.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)?;
    let position = u32::try_from(position.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)?;
    let encoded = i64::from(position)
        .checked_shl(32)
        .and_then(|position| position.checked_add(i64::from(size)))
        .ok_or(ObjectError::Layout)?;
    let word = Word::fixnum(encoded);
    (word.as_fixnum() == Some(encoded))
        .then_some(word)
        .ok_or(ObjectError::Layout)
}
