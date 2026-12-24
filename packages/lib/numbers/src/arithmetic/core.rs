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

fn exact_quotient(
    numerator: Option<Integer>,
    denominator: Option<Integer>,
) -> Result<Number, ObjectError> {
    let (numerator, denominator) = numerator.zip(denominator).ok_or(ObjectError::TypeError)?;
    from_parts(numerator, denominator)
}

fn exact_add(left: &Number, right: &Number, subtract: bool) -> Result<Number, ObjectError> {
    let ((left_numerator, left_denominator), (right_numerator, right_denominator)) =
        exact_parts(left)
            .zip(exact_parts(right))
            .ok_or(ObjectError::TypeError)?;
    let numerator = left_numerator
        .mul(&right_denominator)
        .zip(right_numerator.mul(&left_denominator))
        .and_then(|(left, right)| {
            if subtract {
                left.sub(&right)
            } else {
                left.add(&right)
            }
        });
    exact_quotient(numerator, left_denominator.mul(&right_denominator))
}

fn exact_multiply(left: &Number, right: &Number) -> Result<Number, ObjectError> {
    let ((left_numerator, left_denominator), (right_numerator, right_denominator)) =
        exact_parts(left)
            .zip(exact_parts(right))
            .ok_or(ObjectError::TypeError)?;
    exact_quotient(
        left_numerator.mul(&right_numerator),
        left_denominator.mul(&right_denominator),
    )
}

fn exact_divide(left: &Number, right: &Number) -> Result<Number, ObjectError> {
    let ((left_numerator, left_denominator), (right_numerator, right_denominator)) =
        exact_parts(left)
            .zip(exact_parts(right))
            .ok_or(ObjectError::TypeError)?;
    exact_quotient(
        left_numerator.mul(&right_denominator),
        left_denominator.mul(&right_numerator),
    )
}

/// Two operands after numeric contagion.
enum Operands {
    /// Both are rational.
    Exact(Number, Number),
    /// Both have rational parts and at least one is complex.
    ExactComplex(Number, Number),
    Real(f64, f64),
    Complex((f64, f64), (f64, f64)),
    ComplexReal((f64, f64), f64),
    RealComplex(f64, (f64, f64)),
}

/// Convert both operands to floats when either holds a float.
fn contagion(left: Number, right: Number) -> Result<Operands, ObjectError> {
    let inexact = |value: &Number| matches!(value, Number::Float(_) | Number::Complex(_, _));
    let floats = |value: &Number| {
        if value.is_complex() {
            value.to_rectangular()
        } else {
            value.to_f64().map(|real| (real, 0.0))
        }
    };
    let (left_complex, right_complex) = (left.is_complex(), right.is_complex());
    if !inexact(&left) && !inexact(&right) {
        return Ok(if left_complex || right_complex {
            Operands::ExactComplex(left, right)
        } else {
            Operands::Exact(left, right)
        });
    }
    let (left, right) = (floats(&left)?, floats(&right)?);
    Ok(match (left_complex, right_complex) {
        (true, true) => Operands::Complex(left, right),
        (true, false) => Operands::ComplexReal(left, right.0),
        (false, true) => Operands::RealComplex(left.0, right),
        (false, false) => Operands::Real(left.0, right.0),
    })
}

type PairOperation = fn(Number, Number) -> Result<Number, ObjectError>;

/// Combine rational parts; an exact zero imaginary part leaves a real number.
fn exact_complex(real: Number, imag: Number) -> Number {
    if imag.is_zero() {
        real
    } else {
        Number::ExactComplex(Box::new([real, imag]))
    }
}

/// Apply `operation` to the real parts and to the imaginary parts.
fn componentwise(
    operation: PairOperation,
    left: &Number,
    right: &Number,
) -> Result<Number, ObjectError> {
    let ([left_real, left_imag], [right_real, right_imag]) = (left.parts(), right.parts());
    Ok(exact_complex(
        operation(left_real, right_real)?,
        operation(left_imag, right_imag)?,
    ))
}

/// Multiply matching elements and combine the two products.
fn combine_products(
    operation: PairOperation,
    [left_first, left_second]: [Number; 2],
    [right_first, right_second]: [Number; 2],
) -> Result<Number, ObjectError> {
    operation(
        mul_pair(left_first, right_first)?,
        mul_pair(left_second, right_second)?,
    )
}

/// The complex conjugate; a real number is its own conjugate.
pub fn conjugate(value: Number) -> Result<Number, ObjectError> {
    match value {
        Number::Complex(real, imag) => Ok(Number::Complex(real, -imag)),
        Number::ExactComplex(parts) => {
            let [real, imag] = *parts;
            sub_pair(Number::Integer(0), imag).map(|imag| exact_complex(real, imag))
        }
        Number::Integer(_) | Number::BigInteger(_) | Number::Ratio(_, _) | Number::Float(_) => {
            Ok(value)
        }
    }
}

pub(super) fn add_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match contagion(left, right)? {
        Operands::Exact(left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.add(&right)),
            (None, _) | (Some(_), None) => exact_add(&left, &right, false),
        },
        Operands::ExactComplex(left, right) => componentwise(add_pair, &left, &right),
        Operands::Real(left, right) => Ok(Number::Float(left + right)),
        Operands::Complex(left, right) => Ok(Number::Complex(left.0 + right.0, left.1 + right.1)),
        Operands::ComplexReal((real, imag), other) | Operands::RealComplex(other, (real, imag)) => {
            Ok(Number::Complex(real + other, imag))
        }
    }
}

pub(super) fn sub_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match contagion(left, right)? {
        Operands::Exact(left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.sub(&right)),
            (None, _) | (Some(_), None) => exact_add(&left, &right, true),
        },
        Operands::ExactComplex(left, right) => componentwise(sub_pair, &left, &right),
        Operands::Real(left, right) => Ok(Number::Float(left - right)),
        Operands::Complex(left, right) => Ok(Number::Complex(left.0 - right.0, left.1 - right.1)),
        Operands::ComplexReal((real, imag), other) => Ok(Number::Complex(real - other, imag)),
        Operands::RealComplex(other, (real, imag)) => Ok(Number::Complex(other - real, -imag)),
    }
}

#[expect(
    clippy::suboptimal_flops,
    reason = "keep the component formulas in the conventional order for stable results"
)]
pub(super) fn mul_pair(left: Number, right: Number) -> Result<Number, ObjectError> {
    match contagion(left, right)? {
        Operands::Exact(left, right) => match (as_integer(&left), as_integer(&right)) {
            (Some(left), Some(right)) => integer_result(left.mul(&right)),
            (None, _) | (Some(_), None) => exact_multiply(&left, &right),
        },
        Operands::ExactComplex(left, right) => {
            let (left, [real, imag]) = (left.parts(), right.parts());
            let swapped = [imag.clone(), real.clone()];
            Ok(exact_complex(
                combine_products(sub_pair, left.clone(), [real, imag])?,
                combine_products(add_pair, left, swapped)?,
            ))
        }
        Operands::Real(left, right) => Ok(Number::Float(left * right)),
        Operands::Complex(left, right) => Ok(Number::Complex(
            left.0 * right.0 - left.1 * right.1,
            left.0 * right.1 + left.1 * right.0,
        )),
        Operands::ComplexReal((real, imag), other) | Operands::RealComplex(other, (real, imag)) => {
            Ok(Number::Complex(real * other, imag * other))
        }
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
    match contagion(left, right)? {
        Operands::Exact(left, right) => exact_divide(&left, &right),
        Operands::ExactComplex(left, right) => {
            // left / right = left * conjugate(right) / |right|^2
            let ([real, imag], right) = (left.parts(), right.parts());
            let swapped = [imag.clone(), real.clone()];
            let norm = combine_products(add_pair, right.clone(), right.clone())?;
            let real = combine_products(add_pair, [real, imag], right.clone())?;
            let imag = combine_products(sub_pair, swapped, right)?;
            Ok(exact_complex(
                div_pair(real, norm.clone())?,
                div_pair(imag, norm)?,
            ))
        }
        Operands::Real(left, right) => Ok(Number::Float(left / right)),
        Operands::Complex(left, right) => {
            let denominator = right.0 * right.0 + right.1 * right.1;
            Ok(Number::Complex(
                (left.0 * right.0 + left.1 * right.1) / denominator,
                (left.1 * right.0 - left.0 * right.1) / denominator,
            ))
        }
        Operands::ComplexReal((real, imag), other) => {
            Ok(Number::Complex(real / other, imag / other))
        }
        Operands::RealComplex(other, (real, imag)) => {
            let denominator = real * real + imag * imag;
            Ok(Number::Complex(
                other * real / denominator,
                -other * imag / denominator,
            ))
        }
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
