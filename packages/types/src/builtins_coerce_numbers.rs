use crate::{NamedType, NumberKind, TypeSpecifier};
use ncl_object::{
    Bignum, Complex, DoubleFloat, ObjectError, ObjectRef, Ratio, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, complex_imag, complex_real, double_value,
    make_complex, make_double, ratio_denominator, ratio_numerator, with_root,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ComplexPart {
    Any,
    Float,
    Rational,
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only real type specifiers constrain complex parts."
)]
pub(super) fn complex_part(spec: &TypeSpecifier) -> ComplexPart {
    match spec {
        TypeSpecifier::Named(
            NamedType::Float
            | NamedType::ShortFloat
            | NamedType::SingleFloat
            | NamedType::DoubleFloat
            | NamedType::LongFloat,
        )
        | TypeSpecifier::NumberRange {
            kind: NumberKind::Float,
            ..
        } => ComplexPart::Float,
        TypeSpecifier::Named(
            NamedType::Rational
            | NamedType::Integer
            | NamedType::Fixnum
            | NamedType::Bignum
            | NamedType::Ratio
            | NamedType::Bit,
        )
        | TypeSpecifier::IntegerRange { .. }
        | TypeSpecifier::NumberRange {
            kind: NumberKind::Rational,
            ..
        } => ComplexPart::Rational,
        _ => ComplexPart::Any, // check-added-lines: allow(wildcard) the part type is open
    }
}

/// A rational stays itself unless the part type is a float.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only numbers convert to complex."
)]
pub(super) fn coerce_to_complex(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    part: ComplexPart,
) -> Result<Word, ObjectError> {
    let (real, imaginary) = match classify_object(ctx, object) {
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_)
            if part != ComplexPart::Float =>
        {
            return Ok(object);
        }
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_) => {
            (real_to_f64(ctx, object)?, 0.0)
        }
        ObjectRef::DoubleFloat(_) if part != ComplexPart::Rational => {
            (real_to_f64(ctx, object)?, 0.0)
        }
        ObjectRef::Complex(word) if part != ComplexPart::Rational => {
            let complex = Complex::from_word(word);
            (
                real_to_f64(ctx, complex_real(ctx, complex)?)?,
                real_to_f64(ctx, complex_imag(ctx, complex)?)?,
            )
        }
        _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) not convertible
    };
    let mut real: Word = make_double(ctx, runtime, real)?.into();
    with_root(ctx, &mut real, |ctx, real| {
        let imaginary: Word = make_double(ctx, runtime, imaginary)?.into();
        make_complex(ctx, runtime, *real, imaginary).map(Into::into)
    })
}

fn fixnum_to_f64(value: i64) -> f64 {
    let magnitude = value.unsigned_abs();
    let low = u32::try_from(magnitude & u64::from(u32::MAX)).unwrap_or(0);
    let high = u32::try_from(magnitude >> 32).unwrap_or(0);
    let result = f64::from(high).mul_add(2_f64.powi(32), f64::from(low));
    if value.is_negative() { -result } else { result }
}

fn bignum_to_f64(ctx: &ThreadContext, object: Bignum) -> Result<f64, ObjectError> {
    let sign = bignum_sign(ctx, object)?;
    let magnitude = bignum_limbs(ctx, object)?
        .iter()
        .rev()
        .fold(0.0_f64, |accumulator, limb| {
            accumulator.mul_add(f64::from(u32::MAX) + 1.0, f64::from(*limb))
        });
    Ok(if sign { -magnitude } else { magnitude })
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only real numeric representations can be converted to a floating-point value."
)]
pub(crate) fn real_to_f64(ctx: &ThreadContext, word: Word) -> Result<f64, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => Ok(fixnum_to_f64(value)),
        ObjectRef::DoubleFloat(_) => double_value(ctx, DoubleFloat::from_word(word)),
        ObjectRef::Bignum(_) => bignum_to_f64(ctx, Bignum::from_word(word)),
        ObjectRef::Ratio(_) => {
            let numerator = real_to_f64(ctx, ratio_numerator(ctx, Ratio::from_word(word))?)?;
            let denominator = real_to_f64(ctx, ratio_denominator(ctx, Ratio::from_word(word))?)?;
            Ok(numerator / denominator)
        }
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) only real numbers convert to float.
    }
}

pub(super) fn coerce_to_float(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    let value = real_to_f64(ctx, object)?;
    make_double(ctx, runtime, value).map(Into::into)
}
