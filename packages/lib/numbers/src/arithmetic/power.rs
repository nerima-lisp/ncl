//! `EXP` and `EXPT`.

use std::cmp::Ordering;

use ncl_object::{BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word};

use super::core::{integer_expt, mul_pair};
use super::number::{compare_real, float_overflow, word};
use super::{Number, number_argument, require_nonzero_divisor};
use crate::transcendental::{exp, log, mul};

const fn is_finite(value: &Number) -> bool {
    match value {
        Number::Float(value) => value.is_finite(),
        Number::Complex(real, imag) => real.is_finite() && imag.is_finite(),
        Number::Integer(_)
        | Number::BigInteger(_)
        | Number::Ratio(_, _)
        | Number::ExactComplex(_) => true,
    }
}

/// Return `result`, or signal an overflow when finite operands left the float range.
/// An overflow in an intermediate product can leave a NaN instead of an infinity.
fn finish(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operands_are_finite: bool,
    result: Number,
) -> Result<Word, ObjectError> {
    if operands_are_finite && !is_finite(&result) {
        return Err(float_overflow(ctx, runtime));
    }
    word(ctx, runtime, result)
}

pub fn typed_exp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = number_argument(ctx, runtime, args.required(0)?)?;
    let (real, imag) = value.to_rectangular()?;
    let result = if value.is_complex() {
        let (real, imag) = exp((real, imag));
        Number::Complex(real, imag)
    } else {
        Number::Float(real.exp())
    };
    finish(ctx, runtime, is_finite(&value), result)
}

/// Whether `value` is an odd integer, or `None` when it is not an integer.
fn integer_is_odd(value: &Number) -> Option<bool> {
    match value {
        Number::Integer(value) => Some(value & 1 == 1),
        Number::BigInteger(value) => Some(!value.is_even()),
        Number::Float(value) => (value.fract() == 0.0).then_some(value % 2.0 != 0.0),
        Number::Ratio(_, _) | Number::Complex(_, _) | Number::ExactComplex(_) => None,
    }
}

/// `base^exponent` in floats. The result is real when both operands are real,
/// unless a negative base has an exponent that is not an integer.
fn float_power(base: &Number, exponent: &Number) -> Result<Number, ObjectError> {
    let base_parts = base.to_rectangular()?;
    let exponent_parts = exponent.to_rectangular()?;
    if !base.is_complex() && !exponent.is_complex() {
        if base_parts.0 >= 0.0 || base_parts.0.is_nan() {
            let (base, exponent) = (base_parts.0, exponent_parts.0);
            // A power with a fractional exponent is defined as `exp(y * log(x))`.
            let power = if exponent.fract().abs() > 0.0 {
                (base.ln() * exponent).exp()
            } else {
                base.powf(exponent)
            };
            return Ok(Number::Float(power));
        }
        if let Some(odd) = integer_is_odd(exponent) {
            let magnitude = base_parts.0.abs().powf(exponent_parts.0);
            return Ok(Number::Float(if odd { -magnitude } else { magnitude }));
        }
    } else if exponent.is_zero() {
        return Ok(Number::Complex(1.0, 0.0));
    }
    let (real, imag) = exp(mul(log(base_parts), exponent_parts));
    Ok(Number::Complex(real, imag))
}

pub fn typed_expt(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (base_word, exponent_word) = (args.required(0)?, args.required(1)?);
    let base = number_argument(ctx, runtime, base_word)?;
    let exponent = number_argument(ctx, runtime, exponent_word)?;
    if base.is_zero() {
        let [real, _] = exponent.parts();
        let sign = compare_real(&real, &Number::Integer(0))?;
        if sign == Some(Ordering::Less) {
            require_nonzero_divisor(ctx, &base)?;
        }
        let keeps_contagion = base.is_complex()
            || exponent.is_complex()
            || (base.is_rational() && exponent.is_rational());
        if sign == Some(Ordering::Greater) && keeps_contagion {
            return word(ctx, runtime, mul_pair(base, exponent)?);
        }
    }
    if let Some(result) = integer_expt(ctx, runtime, base_word, exponent_word)? {
        return Ok(result);
    }
    let result = float_power(&base, &exponent)?;
    finish(
        ctx,
        runtime,
        is_finite(&base) && is_finite(&exponent),
        result,
    )
}
