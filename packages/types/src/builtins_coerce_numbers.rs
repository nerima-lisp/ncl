use crate::{NamedType, NumberKind, TypeSpecifier};
use ncl_object::{
    Complex, ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object, complex_imag,
    complex_real, make_complex, make_double, with_root,
};

pub(crate) use ncl_object::real_to_f64;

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

pub(super) fn coerce_to_float(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    let value = real_to_f64(ctx, object)?;
    make_double(ctx, runtime, value).map(Into::into)
}
