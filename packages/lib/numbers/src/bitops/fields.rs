#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the numeric builtin forwards mutable rooted words so garbage collection can update them"
)]

use super::{MultipleValues, ObjectError, Runtime, ThreadContext, Word};
use crate::arithmetic::{Integer, arbitrary_integer, arbitrary_integer_word};

fn byte_parts(spec: Word) -> Result<(u32, u32), ObjectError> {
    let bits = spec
        .as_fixnum()
        .and_then(|bits| u64::try_from(bits).ok())
        .ok_or(ObjectError::TypeError)?;
    Ok((
        u32::try_from(bits & u64::from(u32::MAX)).map_err(|_| ObjectError::TypeError)?,
        u32::try_from(bits >> 32).map_err(|_| ObjectError::TypeError)?,
    ))
}

pub fn byte_size(
    _: &Runtime,
    _: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [spec] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(Word::fixnum(i64::from(byte_parts(*spec)?.0)))
}

pub fn byte_position(
    _: &Runtime,
    _: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [spec] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(Word::fixnum(i64::from(byte_parts(*spec)?.1)))
}

fn shift(value: &Integer, count: i64) -> Result<Integer, ObjectError> {
    value.ash(i128::from(count)).ok_or(ObjectError::Layout)
}

fn low_bits(value: &Integer, size: u32) -> Result<Integer, ObjectError> {
    let above = shift(&shift(value, -i64::from(size))?, i64::from(size))?;
    value.sub(&above).ok_or(ObjectError::Layout)
}

/// The byte of `value` selected by `spec`, moved down to bit zero.
fn field(spec: Word, value: &Integer) -> Result<Integer, ObjectError> {
    let (size, position) = byte_parts(spec)?;
    low_bits(&shift(value, -i64::from(position))?, size)
}

/// The byte of `value` selected by `spec`, left at its position.
fn field_in_place(spec: Word, value: &Integer) -> Result<Integer, ObjectError> {
    shift(&field(spec, value)?, i64::from(byte_parts(spec)?.1))
}

/// `old` with the byte selected by `spec` replaced by `byte`, which is already in position.
fn replace_field(spec: Word, old: &Integer, byte: &Integer) -> Result<Integer, ObjectError> {
    old.sub(&field_in_place(spec, old)?)
        .and_then(|cleared| cleared.add(byte))
        .ok_or(ObjectError::Layout)
}

pub fn ldb(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [spec, value] = args else {
        return Err(ObjectError::TypeError);
    };
    let result = field(*spec, &arbitrary_integer(ctx, *value)?)?;
    arbitrary_integer_word(ctx, runtime, result)
}

pub fn ldb_test(
    _: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [spec, value] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(
        if field(*spec, &arbitrary_integer(ctx, *value)?)?.is_zero() {
            Word::NIL
        } else {
            Word::TRUE
        },
    )
}

pub fn mask_field(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [spec, value] = args else {
        return Err(ObjectError::TypeError);
    };
    let result = field_in_place(*spec, &arbitrary_integer(ctx, *value)?)?;
    arbitrary_integer_word(ctx, runtime, result)
}

pub fn dpb(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [new_value, spec, old_value] = args else {
        return Err(ObjectError::TypeError);
    };
    let (size, position) = byte_parts(*spec)?;
    let low = low_bits(&arbitrary_integer(ctx, *new_value)?, size)?;
    let result = replace_field(
        *spec,
        &arbitrary_integer(ctx, *old_value)?,
        &shift(&low, i64::from(position))?,
    )?;
    arbitrary_integer_word(ctx, runtime, result)
}

pub fn deposit_field(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [new_value, spec, old_value] = args else {
        return Err(ObjectError::TypeError);
    };
    let byte = field_in_place(*spec, &arbitrary_integer(ctx, *new_value)?)?;
    let result = replace_field(*spec, &arbitrary_integer(ctx, *old_value)?, &byte)?;
    arbitrary_integer_word(ctx, runtime, result)
}
