//! Internal number representation and object conversion.

use core::cell::Cell;
use std::cmp::Ordering;

use ncl_conditions::{
    ConditionError, ConditionIdentifier, ConditionSlotValue, make_typed_condition,
};
use ncl_object::Word;
use ncl_object::typed::{ConditionErrorData, LispError};
use ncl_object::{
    ObjectError, ObjectRef, Package, Runtime, ThreadContext, bignum_limbs, bignum_sign,
    classify_object, complex_imag, complex_real, double_value, make_bignum_from_i128,
    make_bignum_from_limbs, make_complex, make_double, make_ratio, ratio_denominator,
    ratio_numerator,
};
use ncl_sys::RootSlot;

use super::big_integer::BigInteger;
use super::integer::Integer;

#[derive(Clone, Debug)]
pub enum Number {
    Integer(i128),
    BigInteger(Integer),
    Ratio(Integer, Integer),
    Float(f64),
    Complex(f64, f64),
    /// Rational real and imaginary parts.
    ExactComplex(Box<[Self; 2]>),
}

impl Number {
    pub fn from_integer(value: Integer) -> Self {
        value
            .to_i128()
            .map_or(Self::BigInteger(value), Self::Integer)
    }

    pub fn to_f64(&self) -> Result<f64, ObjectError> {
        match self {
            Self::Integer(value) => Ok(i128_to_f64(*value)),
            Self::BigInteger(value) => Ok(value.to_f64()),
            Self::Ratio(n, d) => crate::complex::ratio_to_f64(n, d),
            Self::Float(value) => Ok(*value),
            Self::Complex(_, _) | Self::ExactComplex(_) => {
                self.to_rectangular().map(|(real, _)| real)
            }
        }
    }

    /// The real and imaginary parts as floats, each rounded once.
    pub fn to_rectangular(&self) -> Result<(f64, f64), ObjectError> {
        let rounded = |part: &Self| {
            exact_parts(part).map_or_else(
                || part.to_f64(),
                |(numerator, denominator)| crate::complex::ratio_to_f64(&numerator, &denominator),
            )
        };
        let [real, imag] = self.parts();
        Ok((rounded(&real)?, rounded(&imag)?))
    }

    /// The real and imaginary parts; a real number has an exact zero imaginary part.
    pub(super) fn parts(&self) -> [Self; 2] {
        match self {
            Self::Complex(real, imag) => [Self::Float(*real), Self::Float(*imag)],
            Self::ExactComplex(parts) => parts.as_ref().clone(),
            Self::Integer(_) | Self::BigInteger(_) | Self::Ratio(_, _) | Self::Float(_) => {
                [self.clone(), Self::Integer(0)]
            }
        }
    }

    pub(super) const fn is_rational(&self) -> bool {
        matches!(
            self,
            Self::Integer(_) | Self::BigInteger(_) | Self::Ratio(_, _)
        )
    }

    pub(super) const fn is_complex(&self) -> bool {
        matches!(self, Self::Complex(_, _) | Self::ExactComplex(_))
    }

    pub(super) fn is_zero(&self) -> bool {
        match self {
            Self::Integer(value) => *value == 0,
            Self::BigInteger(value) => value.is_zero(),
            Self::Ratio(numerator, _) => numerator.is_zero(),
            Self::Float(value) => *value == 0.0,
            Self::Complex(real, imag) => *real == 0.0 && *imag == 0.0,
            Self::ExactComplex(parts) => parts.iter().all(Self::is_zero),
        }
    }
}

/// The non-negative greatest common divisor.
pub fn gcd(a: Integer, b: Integer) -> Option<Integer> {
    if let (Integer::Small(a), Integer::Small(b)) = (&a, &b) {
        let divisor = BigInteger::gcd_u128(a.unsigned_abs(), b.unsigned_abs());
        return Some(i128::try_from(divisor).map_or_else(
            |_| Integer::from_owned_limbs(false, BigInteger::magnitude_limbs(divisor)),
            Integer::from_i128,
        ));
    }
    let divisor = BigInteger::gcd_abs(a.into_limbs_and_sign().1, b.into_limbs_and_sign().1)?;
    Some(Integer::from_owned_limbs(false, divisor))
}

/// Build a number from parts that share no factor, without reducing them.
pub(super) fn coprime_ratio(numerator: Integer, denominator: Integer) -> Option<Number> {
    if denominator.is_zero() {
        return None;
    }
    if numerator.is_zero() {
        return Some(Number::Integer(0));
    }
    let (numerator, denominator) = if denominator.is_negative() {
        (numerator.negate(), denominator.negate())
    } else {
        (numerator, denominator)
    };
    if denominator.cmp(&Integer::from_i128(1)) == Ordering::Equal {
        Some(Number::from_integer(numerator))
    } else {
        Some(Number::Ratio(numerator, denominator))
    }
}

pub(super) fn ratio(numerator: Integer, denominator: Integer) -> Option<Number> {
    if denominator.is_zero() || denominator.cmp(&Integer::from_i128(1)) == Ordering::Equal {
        return coprime_ratio(numerator, denominator);
    }
    let divisor = gcd(numerator.clone(), denominator.clone())?;
    let (numerator, _) = numerator.div_trunc_rem(&divisor)?;
    let (denominator, _) = denominator.div_trunc_rem(&divisor)?;
    coprime_ratio(numerator, denominator)
}

fn with_root<T>(
    ctx: &mut ThreadContext,
    value: &mut Word,
    f: impl FnOnce(&mut ThreadContext, RootSlot<'_>) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let mut slot = Cell::new(*value);
    let token = ncl_object::push_root(ctx, slot.get_mut());
    let result = f(ctx, RootSlot::new(&slot));
    *value = slot.get();
    if !ncl_object::pop_root(ctx, token) {
        return Err(ObjectError::Layout);
    }
    result
}

pub(super) fn integer(ctx: &ThreadContext, word: Word) -> Result<i128, ObjectError> {
    integer_value(ctx, word)?
        .to_i128()
        .ok_or(ObjectError::TypeError)
}

pub(super) fn integer_value(ctx: &ThreadContext, word: Word) -> Result<Integer, ObjectError> {
    let classification = classify_object(ctx, word);
    if let ObjectRef::Fixnum(value) = classification {
        return Ok(Integer::from_i128(i128::from(value)));
    }
    let ObjectRef::Bignum(value) = classification else {
        return Err(ObjectError::TypeError);
    };
    let object = ncl_object::Bignum::from_word(value);
    let limbs = bignum_limbs(ctx, object)?;
    let negative = bignum_sign(ctx, object)?;
    Ok(Integer::from_owned_limbs(negative, limbs))
}

pub fn number(ctx: &ThreadContext, word: Word) -> Result<Number, ObjectError> {
    let classification = classify_object(ctx, word);
    if let ObjectRef::Fixnum(value) = classification {
        return Ok(Number::Integer(i128::from(value)));
    }
    if let ObjectRef::Bignum(_) = classification {
        return Ok(Number::from_integer(integer_value(ctx, word)?));
    }
    if let ObjectRef::Ratio(value) = classification {
        let object = ncl_object::Ratio::from_word(value);
        return ratio(
            integer_value(ctx, ratio_numerator(ctx, object)?)?,
            integer_value(ctx, ratio_denominator(ctx, object)?)?,
        )
        .ok_or(ObjectError::TypeError);
    }
    if let ObjectRef::DoubleFloat(value) = classification {
        return Ok(Number::Float(double_value(
            ctx,
            ncl_object::DoubleFloat::from_word(value),
        )?));
    }
    if let ObjectRef::Complex(value) = classification {
        let object = ncl_object::Complex::from_word(value);
        let real = number(ctx, complex_real(ctx, object)?)?;
        let imag = number(ctx, complex_imag(ctx, object)?)?;
        return if real.is_rational() && imag.is_rational() {
            Ok(Number::ExactComplex(Box::new([real, imag])))
        } else {
            Ok(Number::Complex(real.to_f64()?, imag.to_f64()?))
        };
    }
    Err(ObjectError::TypeError)
}

/// The float nearest to `value`.
pub fn u64_to_f64(value: u64) -> f64 {
    let limb = |bits: u64| f64::from(u32::try_from(bits & u64::from(u32::MAX)).unwrap_or(0));
    limb(value >> 32) * 4_294_967_296.0 + limb(value)
}

fn i128_to_f64(value: i128) -> f64 {
    let limb = |bits: u128| u64_to_f64(u64::try_from(bits & u128::from(u64::MAX)).unwrap_or(0));
    let bits = value.unsigned_abs();
    let magnitude = limb(bits >> 64).mul_add(18_446_744_073_709_551_616.0, limb(bits));
    if value.is_negative() {
        -magnitude
    } else {
        magnitude
    }
}

fn i128_word(ctx: &mut ThreadContext, runtime: &Runtime, value: i128) -> Result<Word, ObjectError> {
    i64::try_from(value)
        .ok()
        .and_then(|value| {
            let word = Word::fixnum(value);
            (word.as_fixnum() == Some(value)).then_some(word)
        })
        .map_or_else(
            || make_bignum_from_i128(ctx, runtime, value).map(Into::into),
            Ok,
        )
}

pub(super) fn integer_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Integer,
) -> Result<Word, ObjectError> {
    if let Some(value) = value.to_i128() {
        return i128_word(ctx, runtime, value);
    }
    let (negative, limbs) = value.into_limbs_and_sign();
    make_bignum_from_limbs(ctx, runtime, negative, &limbs).map(Into::into)
}

pub fn word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Number,
) -> Result<Word, ObjectError> {
    match value {
        Number::Integer(value) => i128_word(ctx, runtime, value),
        Number::BigInteger(value) => integer_word(ctx, runtime, value),
        Number::Ratio(numerator, denominator) => {
            if denominator.is_zero() {
                return Err(ObjectError::TypeError);
            }
            let mut n = integer_word(ctx, runtime, numerator)?;
            with_root(ctx, &mut n, |ctx, n| {
                let mut d = integer_word(ctx, runtime, denominator)?;
                with_root(ctx, &mut d, |ctx, d| {
                    make_ratio(ctx, runtime, *n, *d).map(Into::into)
                })
            })
        }
        Number::Float(value) => make_double(ctx, runtime, value).map(Into::into),
        Number::Complex(real, imag) => {
            complex_word(ctx, runtime, [Number::Float(real), Number::Float(imag)])
        }
        Number::ExactComplex(parts) => complex_word(ctx, runtime, *parts),
    }
}

fn complex_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    [real, imag]: [Number; 2],
) -> Result<Word, ObjectError> {
    let mut real = word(ctx, runtime, real)?;
    with_root(ctx, &mut real, |ctx, real| {
        let mut imag = word(ctx, runtime, imag)?;
        with_root(ctx, &mut imag, |ctx, imag| {
            make_complex(ctx, runtime, *real, *imag).map(Into::into)
        })
    })
}

pub(super) const fn bool_word(value: bool) -> Word {
    if value { Word::TRUE } else { Word::NIL }
}

pub(super) fn args_numbers(ctx: &ThreadContext, args: &[Word]) -> Result<Vec<Number>, ObjectError> {
    args.iter().map(|arg| number(ctx, *arg)).collect()
}

pub fn exact_parts(value: &Number) -> Option<(Integer, Integer)> {
    match value {
        Number::Integer(value) => Some((Integer::from_i128(*value), Integer::from_i128(1))),
        Number::BigInteger(value) => Some((value.clone(), Integer::from_i128(1))),
        Number::Ratio(numerator, denominator) => Some((numerator.clone(), denominator.clone())),
        Number::Float(_) | Number::Complex(_, _) | Number::ExactComplex(_) => None,
    }
}

pub fn from_parts(numerator: Integer, denominator: Integer) -> Result<Number, ObjectError> {
    ratio(numerator, denominator).ok_or(ObjectError::TypeError)
}

pub fn type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    expected: &str,
) -> ObjectError {
    let package = runtime.ensure_package(ctx, "COMMON-LISP");
    let expected_type = package.and_then(|package| {
        Package::from_word(package)
            .intern(ctx, runtime, expected)
            .map(|(symbol, _)| symbol)
    });
    if let Ok(expected_type) = expected_type {
        ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
            datum,
            expected_type,
        }));
    }
    ObjectError::TypeError
}

/// Record a `FLOATING-POINT-OVERFLOW` condition and return the error that signals it.
pub fn float_overflow(ctx: &mut ThreadContext, runtime: &Runtime) -> ObjectError {
    let slots = [ConditionSlotValue::from_word(Word::NIL); 2];
    let identifier = ConditionIdentifier::FloatingPointOverflow;
    match make_typed_condition(ctx, runtime, identifier, &slots) {
        Ok(condition) => {
            ctx.set_pending_condition(condition.as_word());
            ObjectError::TypeError
        }
        Err(ConditionError::Object(error)) => error,
        Err(_) => ObjectError::Layout,
    }
}

/// The exact rational value of a finite float.
pub fn float_to_exact(value: f64) -> Option<Number> {
    let bits = value.to_bits();
    let negative = bits >> 63 != 0;
    let exponent_bits = i32::try_from((bits >> 52) & 0x7ff).ok()?;
    let fraction = bits & ((1_u64 << 52) - 1);
    let (mantissa, exponent) = if exponent_bits == 0 {
        (fraction, -1074_i32)
    } else {
        (fraction | (1_u64 << 52), exponent_bits - 1075)
    };
    if mantissa == 0 {
        return Some(Number::Integer(0));
    }
    let numerator = Integer::from_i128(i128::from(mantissa));
    let numerator = if negative {
        numerator.negate()
    } else {
        numerator
    };
    if exponent >= 0 {
        numerator
            .ash(i128::from(exponent))
            .map(Number::from_integer)
    } else {
        let denominator = Integer::from_i128(1).ash(i128::from(-exponent))?;
        ratio(numerator, denominator)
    }
}

fn compare_exact(left: &Number, right: &Number) -> Option<Ordering> {
    let (left_numerator, left_denominator) = exact_parts(left)?;
    let (right_numerator, right_denominator) = exact_parts(right)?;
    let left = left_numerator.mul(&right_denominator)?;
    let right = right_numerator.mul(&left_denominator)?;
    Some(left.cmp(&right))
}

pub(super) fn compare_real(left: &Number, right: &Number) -> Result<Option<Ordering>, ObjectError> {
    match (left, right) {
        (Number::Float(left), Number::Float(right)) => return Ok(left.partial_cmp(right)),
        (Number::Float(left), _) => {
            if left.is_nan() {
                return Ok(None);
            }
            if *left == f64::INFINITY {
                return Ok(Some(Ordering::Greater));
            }
            if *left == f64::NEG_INFINITY {
                return Ok(Some(Ordering::Less));
            }
            let exact = float_to_exact(*left).ok_or(ObjectError::Layout)?;
            return Ok(compare_exact(&exact, right));
        }
        (_, Number::Float(right)) => {
            if right.is_nan() {
                return Ok(None);
            }
            if *right == f64::INFINITY {
                return Ok(Some(Ordering::Less));
            }
            if *right == f64::NEG_INFINITY {
                return Ok(Some(Ordering::Greater));
            }
            let exact = float_to_exact(*right).ok_or(ObjectError::Layout)?;
            return Ok(compare_exact(left, &exact));
        }
        _ => {} // check-added-lines: allow(wildcard) remaining pairs are exact reals compared below
    }
    Ok(compare_exact(left, right))
}

pub(super) fn numbers_equal(left: &Number, right: &Number) -> Result<bool, ObjectError> {
    let same = |left: &Number, right: &Number| {
        compare_real(left, right).map(|ordering| ordering == Some(Ordering::Equal))
    };
    if left.is_complex() || right.is_complex() {
        let ([left_real, left_imag], [right_real, right_imag]) = (left.parts(), right.parts());
        return Ok(same(&left_real, &right_real)? && same(&left_imag, &right_imag)?);
    }
    same(left, right)
}
