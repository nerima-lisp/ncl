//! Numeric predicates and the core arithmetic callbacks.

use std::borrow::Cow;

use ncl_object::Word;
use ncl_object::{ObjectError, ObjectRef, Runtime, ThreadContext, classify_object};

use super::integer::Integer;
use super::number::{Number, coprime_ratio, exact_parts, from_parts, integer, number, word};

const fn as_integer(value: &Number) -> Option<Cow<'_, Integer>> {
    match value {
        Number::Integer(value) => Some(Cow::Owned(Integer::from_i128(*value))),
        Number::BigInteger(value) => Some(Cow::Borrowed(value)),
        Number::Ratio(_, _) | Number::Float(_) | Number::Complex(_, _) => None,
    }
}

fn integer_result(value: Option<Integer>) -> Result<Number, ObjectError> {
    value
        .map(Number::from_integer)
        .ok_or(ObjectError::TypeError)
}

fn exact_add(left: &Number, right: &Number, subtract: bool) -> Result<Number, ObjectError> {
    let (left_numerator, left_denominator) = exact_parts(left).ok_or(ObjectError::TypeError)?;
    let (right_numerator, right_denominator) = exact_parts(right).ok_or(ObjectError::TypeError)?;
    let left = left_numerator
        .mul(&right_denominator)
        .ok_or(ObjectError::TypeError)?;
    let right = right_numerator
        .mul(&left_denominator)
        .ok_or(ObjectError::TypeError)?;
    let numerator = if subtract {
        left.sub(&right)
    } else {
        left.add(&right)
    }
    .ok_or(ObjectError::TypeError)?;
    let denominator = left_denominator
        .mul(&right_denominator)
        .ok_or(ObjectError::TypeError)?;
    from_parts(numerator, denominator)
}

fn exact_multiply(left: &Number, right: &Number) -> Result<Number, ObjectError> {
    let (left_numerator, left_denominator) = exact_parts(left).ok_or(ObjectError::TypeError)?;
    let (right_numerator, right_denominator) = exact_parts(right).ok_or(ObjectError::TypeError)?;
    let numerator = left_numerator
        .mul(&right_numerator)
        .ok_or(ObjectError::TypeError)?;
    let denominator = left_denominator
        .mul(&right_denominator)
        .ok_or(ObjectError::TypeError)?;
    from_parts(numerator, denominator)
}

fn exact_divide(left: &Number, right: &Number) -> Result<Number, ObjectError> {
    let (left_numerator, left_denominator) = exact_parts(left).ok_or(ObjectError::TypeError)?;
    let (right_numerator, right_denominator) = exact_parts(right).ok_or(ObjectError::TypeError)?;
    let numerator = left_numerator
        .mul(&right_denominator)
        .ok_or(ObjectError::TypeError)?;
    let denominator = left_denominator
        .mul(&right_numerator)
        .ok_or(ObjectError::TypeError)?;
    from_parts(numerator, denominator)
}

pub(super) fn add_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match (left, right) {
        (Number::Complex(left_real, left_imag), Number::Complex(right_real, right_imag)) => Ok(
            Number::Complex(left_real + right_real, left_imag + right_imag),
        ),
        (Number::Complex(real, imag), other) => Ok(Number::Complex(real + other.to_f64()?, imag)),
        (other, Number::Complex(real, imag)) => Ok(Number::Complex(other.to_f64()? + real, imag)),
        (Number::Float(left), other) => Ok(Number::Float(left + other.to_f64()?)),
        (other, Number::Float(right)) => Ok(Number::Float(other.to_f64()? + right)),
        (left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.add(&right)),
            (None, _) | (Some(_), None) => exact_add(&left, &right, false),
        },
    }
}

pub(super) fn sub_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match (left, right) {
        (Number::Complex(left_real, left_imag), Number::Complex(right_real, right_imag)) => Ok(
            Number::Complex(left_real - right_real, left_imag - right_imag),
        ),
        (Number::Complex(real, imag), other) => Ok(Number::Complex(real - other.to_f64()?, imag)),
        (other, Number::Complex(real, imag)) => Ok(Number::Complex(other.to_f64()? - real, -imag)),
        (Number::Float(left), other) => Ok(Number::Float(left - other.to_f64()?)),
        (other, Number::Float(right)) => Ok(Number::Float(other.to_f64()? - right)),
        (left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.sub(&right)),
            (None, _) | (Some(_), None) => exact_add(&left, &right, true),
        },
    }
}

#[expect(
    clippy::suboptimal_flops,
    reason = "keep the component formulas in the conventional order for stable results"
)]
pub(super) fn mul_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match (left, right) {
        (Number::Complex(left_real, left_imag), Number::Complex(right_real, right_imag)) => {
            Ok(Number::Complex(
                left_real * right_real - left_imag * right_imag,
                left_real * right_imag + left_imag * right_real,
            ))
        }
        (Number::Complex(real, imag), other) | (other, Number::Complex(real, imag)) => {
            let value = other.to_f64()?;
            Ok(Number::Complex(real * value, imag * value))
        }
        (Number::Float(left), other) => Ok(Number::Float(left * other.to_f64()?)),
        (other, Number::Float(right)) => Ok(Number::Float(other.to_f64()? * right)),
        (left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.mul(&right)),
            (None, _) | (Some(_), None) => exact_multiply(&left, &right),
        },
    }
}

#[expect(
    clippy::suboptimal_flops,
    reason = "keep the component formulas in the conventional order for stable results"
)]
pub(super) fn div_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    if right.is_zero() {
        return Err(ObjectError::TypeError);
    }
    match (left, right) {
        (Number::Complex(left_real, left_imag), Number::Complex(right_real, right_imag)) => {
            let denominator = right_real * right_real + right_imag * right_imag;
            Ok(Number::Complex(
                (left_real * right_real + left_imag * right_imag) / denominator,
                (left_imag * right_real - left_real * right_imag) / denominator,
            ))
        }
        (Number::Complex(real, imag), other) => {
            let value = other.to_f64()?;
            Ok(Number::Complex(real / value, imag / value))
        }
        (other, Number::Complex(real, imag)) => {
            let value = other.to_f64()?;
            let denominator = real * real + imag * imag;
            Ok(Number::Complex(
                value * real / denominator,
                -value * imag / denominator,
            ))
        }
        (Number::Float(left), other) => Ok(Number::Float(left / other.to_f64()?)),
        (other, Number::Float(right)) => Ok(Number::Float(other.to_f64()? / right)),
        (left, right) => exact_divide(&left, &right),
    }
}

/// Compute `base^exponent` exactly by repeated squaring when `base` is an
/// integer or ratio and `exponent` is an integer, returning `Ok(None)` when
/// either operand requires the transcendental float/complex path or the
/// exponent is not representable by the current exact exponent loop.
pub fn integer_expt(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    base: Word,
    exponent: Word,
) -> Result<Option<Word>, ObjectError> {
    let base_is_exact = matches!(
        classify_object(ctx, base),
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_)
    );
    let exponent_is_integer = matches!(
        classify_object(ctx, exponent),
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_)
    );
    if !base_is_exact || !exponent_is_integer {
        return Ok(None);
    }
    let base_number = number(ctx, base)?;
    let exponent_value = integer(ctx, exponent)?;
    let Some(result) = checked_integer_power(&base_number, exponent_value) else {
        return Ok(None);
    };
    word(ctx, runtime, result).map(Some)
}

fn integer_power(mut base: Integer, mut exponent: u128) -> Option<Integer> {
    let mut result = Integer::from_i128(1);
    while exponent > 0 {
        if exponent & 1 == 1 {
            result = result.mul(&base)?;
        }
        exponent >>= 1;
        if exponent > 0 {
            base = base.mul(&base)?;
        }
    }
    Some(result)
}

/// Raise the numerator and denominator separately: powers of coprime integers
/// stay coprime, so no reduction is needed. `None` signals an unsupported exact
/// result, letting the caller use the float path.
pub(super) fn checked_integer_power(base: &Number, exponent: i128) -> Option<Number> {
    let (numerator, denominator) = exact_parts(base)?;
    let numerator = integer_power(numerator, exponent.unsigned_abs())?;
    let denominator = integer_power(denominator, exponent.unsigned_abs())?;
    if exponent < 0 {
        coprime_ratio(denominator, numerator)
    } else {
        coprime_ratio(numerator, denominator)
    }
}
