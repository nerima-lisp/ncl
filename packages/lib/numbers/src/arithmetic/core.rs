//! Numeric predicates and the core arithmetic callbacks.

use std::borrow::Cow;

use ncl_object::Word;
use ncl_object::{ObjectError, ObjectRef, Runtime, ThreadContext, classify_object};

use super::integer::Integer;
use super::number::{Number, coprime_ratio, exact_parts, from_parts, integer, word};
use super::number_argument;

const fn as_integer(value: &Number) -> Option<Cow<'_, Integer>> {
    match value {
        Number::Integer(value) => Some(Cow::Owned(Integer::from_i128(*value))),
        Number::BigInteger(value) => Some(Cow::Borrowed(value)),
        Number::Ratio(_, _)
        | Number::Float(_)
        | Number::Complex(_, _)
        | Number::ExactComplex(_) => None,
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

/// The parts of two operands that need exact complex arithmetic: at least one
/// is an exact complex number and neither holds a float.
fn exact_complex_operands(left: &Number, right: &Number) -> Option<([Number; 2], [Number; 2])> {
    let inexact = |value: &Number| matches!(value, Number::Float(_) | Number::Complex(_, _));
    let complex = |value: &Number| matches!(value, Number::ExactComplex(_));
    ((complex(left) || complex(right)) && !inexact(left) && !inexact(right))
        .then(|| (left.parts(), right.parts()))
}

/// Combine rational parts; an exact zero imaginary part leaves a real number.
fn exact_complex(real: Number, imag: Number) -> Number {
    if imag.is_zero() {
        real
    } else {
        Number::ExactComplex(Box::new([real, imag]))
    }
}

/// Convert an exact complex number to floats; other numbers stay as they are.
fn float_complex(value: Number) -> Result<Number, ObjectError> {
    if let Number::ExactComplex(_) = value {
        let (real, imag) = value.to_rectangular()?;
        return Ok(Number::Complex(real, imag));
    }
    Ok(value)
}

/// The complex conjugate; a real number is its own conjugate.
pub fn conjugate(value: Number) -> Result<Number, ObjectError> {
    match value {
        Number::Complex(real, imag) => Ok(Number::Complex(real, -imag)),
        Number::ExactComplex(parts) => {
            let [real, imag] = *parts;
            Ok(exact_complex(real, sub_pair(Number::Integer(0), imag)?))
        }
        Number::Integer(_) | Number::BigInteger(_) | Number::Ratio(_, _) | Number::Float(_) => {
            Ok(value)
        }
    }
}

pub(super) fn add_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    if let Some(([left_real, left_imag], [right_real, right_imag])) =
        exact_complex_operands(&left, &right)
    {
        return Ok(exact_complex(
            add_pair(left_real, right_real)?,
            add_pair(left_imag, right_imag)?,
        ));
    }
    match (float_complex(left)?, float_complex(right)?) {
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
    if let Some(([left_real, left_imag], [right_real, right_imag])) =
        exact_complex_operands(&left, &right)
    {
        return Ok(exact_complex(
            sub_pair(left_real, right_real)?,
            sub_pair(left_imag, right_imag)?,
        ));
    }
    match (float_complex(left)?, float_complex(right)?) {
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

fn exact_complex_product(
    [left_real, left_imag]: [Number; 2],
    [right_real, right_imag]: [Number; 2],
) -> Result<Number, ObjectError> {
    let real = sub_pair(
        mul_pair(left_real.clone(), right_real.clone())?,
        mul_pair(left_imag.clone(), right_imag.clone())?,
    )?;
    let imag = add_pair(
        mul_pair(left_real, right_imag)?,
        mul_pair(left_imag, right_real)?,
    )?;
    Ok(exact_complex(real, imag))
}

#[expect(
    clippy::suboptimal_flops,
    reason = "keep the component formulas in the conventional order for stable results"
)]
pub(super) fn mul_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    if let Some((left, right)) = exact_complex_operands(&left, &right) {
        return exact_complex_product(left, right);
    }
    match (float_complex(left)?, float_complex(right)?) {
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
    if let Some((left, [real, imag])) = exact_complex_operands(&left, &right) {
        let norm = add_pair(
            mul_pair(real.clone(), real.clone())?,
            mul_pair(imag.clone(), imag.clone())?,
        )?;
        let reciprocal = [
            div_pair(real, norm.clone())?,
            div_pair(sub_pair(Number::Integer(0), imag)?, norm)?,
        ];
        return exact_complex_product(left, reciprocal);
    }
    match (float_complex(left)?, float_complex(right)?) {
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

/// Compute `base^exponent` exactly by repeated squaring when `base` is a
/// rational or a complex number with rational parts and `exponent` is an integer, returning `Ok(None)` when
/// either operand requires the transcendental float/complex path or the
/// exponent is not representable by the current exact exponent loop.
pub(super) fn integer_expt(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    base: Word,
    exponent: Word,
) -> Result<Option<Word>, ObjectError> {
    if !matches!(
        classify_object(ctx, exponent),
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_)
    ) {
        return Ok(None);
    }
    let base = number_argument(ctx, runtime, base)?;
    let result = match base {
        Number::Float(_) | Number::Complex(_, _) => None,
        Number::ExactComplex(_) => Some(complex_power(base, integer(ctx, exponent)?)?),
        Number::Integer(_) | Number::BigInteger(_) | Number::Ratio(_, _) => {
            checked_integer_power(&base, integer(ctx, exponent)?)
        }
    };
    result.map(|value| word(ctx, runtime, value)).transpose()
}

/// Raise an exact complex number to an integer power. Each step halves the
/// remaining exponent, so the loop ends after at most 128 steps.
fn complex_power(mut base: Number, exponent: i128) -> Result<Number, ObjectError> {
    let mut result = Number::Integer(1);
    let mut remaining = exponent.unsigned_abs();
    while remaining > 0 {
        if remaining & 1 == 1 {
            result = mul_pair(result, base.clone())?;
        }
        remaining >>= 1;
        if remaining > 0 {
            base = mul_pair(base.clone(), base)?;
        }
    }
    if exponent < 0 {
        div_pair(Number::Integer(1), result)
    } else {
        Ok(result)
    }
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
