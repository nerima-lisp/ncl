use super::{
    Integer, Number, ObjectError, Runtime, ThreadContext, Word, add_pair, args_numbers, div_pair,
    mul_pair, number, ratio, sub_pair, word,
};
use ncl_object::{ArithmeticError, LispError};

pub fn add(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    let value = ns.into_iter().try_fold(Number::Integer(0), add_pair)?;
    word(ctx, runtime, value)
}
pub fn sub(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    let first = ns.first().cloned().ok_or(ObjectError::TypeError)?;
    let value = if ns.len() == 1 {
        negate(first)
    } else {
        ns.iter().skip(1).cloned().try_fold(first, sub_pair)?
    };
    word(ctx, runtime, value)
}

/// `value` with the sign of each part flipped, float zeros included.
fn negate(value: Number) -> Number {
    match value {
        Number::Integer(value) => Number::from_integer(Integer::from_i128(value).negate()),
        Number::BigInteger(value) => Number::from_integer(value.negate()),
        Number::Ratio(numerator, denominator) => Number::Ratio(numerator.negate(), denominator),
        Number::Float(value) => Number::Float(-value),
        Number::Complex(real, imag) => Number::Complex(-real, -imag),
        Number::ExactComplex(parts) => Number::ExactComplex(Box::new(parts.map(negate))),
    }
}

pub fn mul(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    let value = ns.into_iter().try_fold(Number::Integer(1), mul_pair)?;
    word(ctx, runtime, value)
}
pub fn div(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    let first = ns.first().cloned().ok_or(ObjectError::TypeError)?;
    ns.iter()
        .skip(usize::from(ns.len() > 1))
        .try_for_each(|divisor| require_nonzero_divisor(ctx, divisor))?;
    let value = if ns.len() == 1 {
        div_pair(Number::Integer(1), first)?
    } else {
        ns.iter().skip(1).cloned().try_fold(first, div_pair)?
    };
    word(ctx, runtime, value)
}

/// Signal `DIVISION-BY-ZERO` when `divisor` is zero.
pub fn require_nonzero_divisor(
    ctx: &mut ThreadContext,
    divisor: &Number,
) -> Result<(), ObjectError> {
    if divisor.is_zero() {
        ctx.set_pending_lisp_error(LispError::ArithmeticError(ArithmeticError::DivisionByZero));
        return Err(ObjectError::TypeError);
    }
    Ok(())
}

pub fn one_plus(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let value = *args.first().ok_or(ObjectError::TypeError)?;
    add(ctx, runtime, &[value, Word::fixnum(1)])
}
pub fn one_minus(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let value = *args.first().ok_or(ObjectError::TypeError)?;
    sub(ctx, runtime, &[value, Word::fixnum(1)])
}
pub fn abs(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let n = number(ctx, *args.first().ok_or(ObjectError::TypeError)?)?;
    word(ctx, runtime, abs_number(n)?)
}

pub(super) fn abs_number(value: Number) -> Result<Number, ObjectError> {
    match value {
        Number::Complex(_, _) | Number::ExactComplex(_) => {
            let (real, imag) = value.to_rectangular()?;
            Ok(Number::Float(real.hypot(imag)))
        }
        Number::Integer(value) => Ok(Number::from_integer(Integer::from_i128(value).abs())),
        Number::BigInteger(value) => Ok(Number::from_integer(value.abs())),
        Number::Ratio(numerator, denominator) => {
            ratio(numerator.abs(), denominator).ok_or(ObjectError::TypeError)
        }
        Number::Float(value) => Ok(Number::Float(value.abs())),
    }
}
pub fn signum(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let n = number(ctx, *args.first().ok_or(ObjectError::TypeError)?)?;
    word(
        ctx,
        runtime,
        match n {
            Number::Complex(_, _) | Number::ExactComplex(_) => {
                let (r, i) = n.to_rectangular()?;
                let d = r.hypot(i);
                if d == 0.0 {
                    Number::Complex(0.0, 0.0)
                } else {
                    Number::Complex(r / d, i / d)
                }
            }
            Number::Integer(v) => Number::Integer(v.signum()),
            Number::BigInteger(v) => Number::from_integer(v.signum()),
            Number::Ratio(numerator, _) => Number::from_integer(numerator.signum()),
            Number::Float(v) if v == 0.0 => Number::Float(v),
            Number::Float(v) => Number::Float(v.signum()),
        },
    )
}
