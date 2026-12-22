//! Complex-number accessors and constructors.

use core::cell::Cell;

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object, complex_imag, complex_real, double_value, make_complex, make_double,
    ratio_denominator, ratio_numerator,
};
use ncl_sys::RootSlot;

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

fn shift_integer(
    value: &crate::arithmetic::Integer,
    shift: i128,
) -> Result<crate::arithmetic::Integer, ObjectError> {
    value.ash(shift).ok_or(ObjectError::Layout)
}

fn integer_bits(value: &crate::arithmetic::Integer) -> usize {
    let (_, limbs) = value.clone().into_limbs_and_sign();
    limbs.last().map_or(0, |high| {
        limbs.len().saturating_sub(1).saturating_mul(32)
            + usize::try_from(32 - high.leading_zeros()).unwrap_or(0)
    })
}

pub fn ratio_to_f64(
    numerator: &crate::arithmetic::Integer,
    denominator: &crate::arithmetic::Integer,
) -> Result<f64, ObjectError> {
    use core::cmp::Ordering;

    if denominator.is_zero() {
        return Err(ObjectError::TypeError);
    }
    let sign = u64::from(numerator.is_negative() != denominator.is_negative()) << 63;
    if numerator.is_zero() {
        return Ok(f64::from_bits(sign));
    }
    let n = numerator.abs();
    let d = denominator.abs();
    let mut exponent = i128::try_from(integer_bits(&n)).unwrap_or(i128::MAX)
        - i128::try_from(integer_bits(&d)).unwrap_or(i128::MAX);
    if exponent > 1024 {
        return Ok(f64::from_bits(sign | f64::INFINITY.to_bits()));
    }
    if exponent < -1075 {
        return Ok(f64::from_bits(sign));
    }
    let ordering = if exponent >= 0 {
        n.cmp(&shift_integer(&d, exponent)?)
    } else {
        shift_integer(&n, -exponent)?.cmp(&d)
    };
    if ordering == Ordering::Less {
        exponent -= 1;
    }
    if exponent > 1023 {
        return Ok(f64::from_bits(sign | f64::INFINITY.to_bits()));
    }
    let shift = if exponent < -1022 {
        1074
    } else {
        52 - exponent
    };
    let (scaled_n, scaled_d) = if shift >= 0 {
        (shift_integer(&n, shift)?, d)
    } else {
        (n, shift_integer(&d, -shift)?)
    };
    let (quotient, remainder) = scaled_n
        .div_trunc_rem(&scaled_d)
        .ok_or(ObjectError::Layout)?;
    let mut fraction = quotient
        .to_i128()
        .and_then(|value| u64::try_from(value).ok())
        .ok_or(ObjectError::Layout)?;
    let rounding = remainder
        .add(&remainder)
        .ok_or(ObjectError::Layout)?
        .cmp(&scaled_d);
    if rounding == Ordering::Greater || (rounding == Ordering::Equal && fraction & 1 != 0) {
        fraction += 1;
    }
    if exponent < -1022 {
        return Ok(f64::from_bits(sign | fraction));
    }
    if fraction == 1_u64 << 53 {
        fraction >>= 1;
        exponent += 1;
    }
    let biased = u64::try_from(exponent + 1023).map_err(|_| ObjectError::Layout)?;
    Ok(f64::from_bits(
        sign | (biased << 52) | (fraction - (1_u64 << 52)),
    ))
}

fn real(ctx: &ThreadContext, value: Word) -> Result<f64, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) => {
            Ok(crate::arithmetic::Integer::from_i128(i128::from(value)).to_f64())
        }
        ObjectRef::Bignum(_) => ratio_to_f64(
            &crate::arithmetic::arbitrary_integer(ctx, value)?,
            &crate::arithmetic::Integer::from_i128(1),
        ),
        ObjectRef::Ratio(value) => {
            let ratio = ncl_object::Ratio::from_word(value);
            let numerator =
                crate::arithmetic::arbitrary_integer(ctx, ratio_numerator(ctx, ratio)?)?;
            let denominator =
                crate::arithmetic::arbitrary_integer(ctx, ratio_denominator(ctx, ratio)?)?;
            ratio_to_f64(&numerator, &denominator)
        }
        ObjectRef::DoubleFloat(value) => {
            double_value(ctx, ncl_object::DoubleFloat::from_word(value))
        }
        _ => Err(ObjectError::TypeError),
    }
}

fn rational_zero(ctx: &ThreadContext, value: Word) -> Result<bool, ObjectError> {
    let integer = if let ObjectRef::Ratio(value) = classify_object(ctx, value) {
        ratio_numerator(ctx, ncl_object::Ratio::from_word(value))?
    } else {
        value
    };
    Ok(crate::arithmetic::arbitrary_integer(ctx, integer)?.is_zero())
}

fn real_kind(ctx: &ThreadContext, value: Word) -> Result<bool, ObjectError> {
    let kind = classify_object(ctx, value);
    if matches!(
        kind,
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_)
    ) {
        Ok(false)
    } else if matches!(kind, ObjectRef::DoubleFloat(_)) {
        Ok(true)
    } else {
        Err(ObjectError::TypeError)
    }
}

fn component(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
    imaginary: bool,
) -> Result<Word, ObjectError> {
    let ObjectRef::Complex(value) = classify_object(ctx, value) else {
        let is_float = real_kind(ctx, value)?;
        return if !imaginary {
            Ok(value)
        } else if is_float {
            make_double(ctx, runtime, 0.0).map(Into::into)
        } else {
            Ok(Word::fixnum(0))
        };
    };
    let value = if imaginary {
        complex_imag(ctx, ncl_object::Complex::from_word(value))?
    } else {
        complex_real(ctx, ncl_object::Complex::from_word(value))?
    };
    Ok(value)
}

pub fn typed_complex(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut real_arg = args.required(0)?;
    let mut imag_arg = args.get(1).unwrap_or(Word::fixnum(0));
    with_root(ctx, &mut real_arg, |ctx, real_slot| {
        with_root(ctx, &mut imag_arg, |ctx, imag_slot| {
            let real_float = real_kind(ctx, real_slot.get())?;
            let imag_float = real_kind(ctx, imag_slot.get())?;
            if !real_float && !imag_float {
                return if rational_zero(ctx, imag_slot.get())? {
                    Ok(real_slot.get())
                } else {
                    make_complex(ctx, runtime, real_slot.get(), imag_slot.get()).map(Into::into)
                };
            }
            let real_value = real(ctx, real_slot.get())?;
            let imag_value = real(ctx, imag_slot.get())?;
            if (!real_float && real_value.is_infinite())
                || (!imag_float && imag_value.is_infinite())
            {
                let condition = ncl_conditions::make_typed_condition(
                    ctx,
                    runtime,
                    ncl_conditions::ConditionIdentifier::FloatingPointOverflow,
                    &[
                        ncl_conditions::ConditionSlotValue::from_word(Word::NIL),
                        ncl_conditions::ConditionSlotValue::from_word(Word::NIL),
                    ],
                )
                .map_err(|error| {
                    if let ncl_conditions::ConditionError::Object(error) = error {
                        error
                    } else {
                        ObjectError::Layout
                    }
                })?;
                ctx.set_pending_condition(condition.as_word());
                return Err(ObjectError::TypeError);
            }
            let mut real = make_double(ctx, runtime, real_value)?.into();
            with_root(ctx, &mut real, |ctx, real| {
                let mut imag = make_double(ctx, runtime, imag_value)?.into();
                with_root(ctx, &mut imag, |ctx, imag| {
                    make_complex(ctx, runtime, *real, *imag).map(Into::into)
                })
            })
        })
    })
}

pub fn typed_conjugate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut value = args.required(0)?;
    with_root(ctx, &mut value, |ctx, value| {
        if let ObjectRef::Complex(value) = classify_object(ctx, *value) {
            let object = ncl_object::Complex::from_word(value);
            let mut real_word = complex_real(ctx, object)?;
            let imag_value = -real(ctx, complex_imag(ctx, object)?)?;
            with_root(ctx, &mut real_word, |ctx, real_word| {
                let mut imag = make_double(ctx, runtime, imag_value)?.into();
                with_root(ctx, &mut imag, |ctx, imag| {
                    make_complex(ctx, runtime, *real_word, *imag).map(Into::into)
                })
            })
        } else {
            real(ctx, *value)?;
            Ok(*value)
        }
    })
}

pub fn typed_realpart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    component(ctx, runtime, args.required(0)?, false)
}
pub fn typed_imagpart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    component(ctx, runtime, args.required(0)?, true)
}

pub fn typed_phase(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    let (real_value, imag_value) = match classify_object(ctx, value) {
        ObjectRef::Complex(value) => {
            let object = ncl_object::Complex::from_word(value);
            (
                real(ctx, complex_real(ctx, object)?)?,
                real(ctx, complex_imag(ctx, object)?)?,
            )
        }
        _ => (real(ctx, value)?, 0.0),
    };
    make_double(ctx, runtime, imag_value.atan2(real_value)).map(Into::into)
}

pub fn typed_cis(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let angle = real(ctx, args.required(0)?)?;
    let mut real = make_double(ctx, runtime, angle.cos())?.into();
    with_root(ctx, &mut real, |ctx, real| {
        let mut imag = make_double(ctx, runtime, angle.sin())?.into();
        with_root(ctx, &mut imag, |ctx, imag| {
            make_complex(ctx, runtime, *real, *imag).map(Into::into)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::ratio_to_f64;
    use crate::arithmetic::Integer;

    #[test]
    fn ratio_float_rounding_handles_ties_and_extremes() {
        let i = Integer::from_i128;
        let ratio = |n, d| {
            ratio_to_f64(&i(n), &i(d))
                .unwrap_or_else(|error| panic!("{error}"))
                .to_bits()
        };
        assert_eq!(ratio(1, 3), (1.0_f64 / 3.0).to_bits());
        assert_eq!(ratio(-1, 2), (-0.5_f64).to_bits());
        assert_eq!(ratio((1_i128 << 53) + 1, 1_i128 << 53), 1.0_f64.to_bits());
        assert_eq!(
            ratio((1_i128 << 53) + 3, 1_i128 << 53),
            (1.0_f64 + 2.0_f64.powi(-51)).to_bits()
        );
        assert_eq!(ratio((1_i128 << 54) - 1, 1_i128 << 53), 2.0_f64.to_bits());
        let power = |n| i(1).ash(n).unwrap_or_else(|| panic!("shift {n}"));
        let bits = |n, d| {
            ratio_to_f64(&n, &d)
                .unwrap_or_else(|error| panic!("{error}"))
                .to_bits()
        };
        assert_eq!(bits(i(1), power(1074)), 1);
        assert_eq!(bits(i(1), power(1075)), 0);
        assert_eq!(bits(i(3), power(1075)), 2);
        assert_eq!(bits(i(1), power(1077)), 0);
        assert_eq!(bits(power(1026), i(1)), f64::INFINITY.to_bits());
        assert_eq!(bits(power(1024), i(1)), f64::INFINITY.to_bits());
        assert_eq!(bits(power(100), i(1)), 2.0_f64.powi(100).to_bits());
        assert_eq!(bits(i(1), i(-2)), (-0.5_f64).to_bits());
        assert_eq!(bits(i(0), i(-2)), (-0.0_f64).to_bits());
        assert!(ratio_to_f64(&i(1), &i(0)).is_err());
    }

    #[test]
    fn ratio_float_rounding_agrees_with_binary64_division_for_small_integers() {
        for numerator in -80..=80 {
            for denominator in 1..=80 {
                let actual = ratio_to_f64(
                    &Integer::from_i128(i128::from(numerator)),
                    &Integer::from_i128(i128::from(denominator)),
                )
                .unwrap_or_else(|error| panic!("{error}"));
                let expected = f64::from(numerator) / f64::from(denominator);
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "{numerator}/{denominator}"
                );
            }
        }
    }
}
