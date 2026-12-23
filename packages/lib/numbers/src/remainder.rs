//! Common Lisp remainder, divisor, and integer-root builtins.

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object,
};

use crate::arithmetic::{
    Number, exact_parts, from_parts, real_number, require_nonzero_divisor, word,
};

fn gcd(a: i128, b: i128) -> Option<i128> {
    let mut ua = a.unsigned_abs();
    let mut ub = b.unsigned_abs();
    while ub != 0 {
        (ua, ub) = (ub, ua % ub);
    }
    i128::try_from(ua).ok()
}
fn integer(ctx: &ThreadContext, word: Word) -> Result<i128, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => Ok(i128::from(value)),
        ObjectRef::Bignum(value) => {
            let limbs = bignum_limbs(ctx, ncl_object::Bignum::from_word(value))?;
            if limbs.len() > 4 {
                return Err(ObjectError::TypeError);
            }
            let magnitude =
                limbs
                    .into_iter()
                    .enumerate()
                    .try_fold(0u128, |value, (index, limb)| {
                        let shift = u32::try_from(index)
                            .ok()
                            .and_then(|index| index.checked_mul(32))
                            .ok_or(ObjectError::TypeError)?;
                        u128::from(limb)
                            .checked_shl(shift)
                            .and_then(|limb| value.checked_add(limb))
                            .ok_or(ObjectError::TypeError)
                    })?;
            if bignum_sign(ctx, ncl_object::Bignum::from_word(value))? {
                if magnitude == (1u128 << 127) {
                    Ok(i128::MIN)
                } else {
                    i128::try_from(magnitude)
                        .ok()
                        .and_then(i128::checked_neg)
                        .ok_or(ObjectError::TypeError)
                }
            } else {
                i128::try_from(magnitude).map_err(|_| ObjectError::TypeError)
            }
        }
        _ => Err(ObjectError::TypeError),
    }
}
fn exact_remainder(value: &Number, divisor: &Number, floor: bool) -> Option<Number> {
    let (value_n, value_d) = exact_parts(value)?;
    let (divisor_n, divisor_d) = exact_parts(divisor)?;
    let numerator = value_n.mul(&divisor_d)?;
    let denominator = value_d.mul(&divisor_n)?;
    let (_, remainder) = if floor {
        numerator.div_floor_rem(&denominator)?
    } else {
        numerator.div_trunc_rem(&denominator)?
    };
    from_parts(remainder, value_d.mul(&divisor_d)?).ok()
}
fn remainder(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    floor: bool,
) -> Result<Word, ObjectError> {
    let value = real_number(ctx, args.required(0)?)?;
    let divisor = real_number(ctx, args.required(1)?)?;
    require_nonzero_divisor(ctx, &divisor)?;
    if let Some(value) = exact_remainder(&value, &divisor, floor) {
        return word(ctx, runtime, value);
    }
    let value_float = value.to_f64()?;
    let divisor_float = divisor.to_f64()?;
    if divisor_float == 0.0 {
        return Err(ObjectError::TypeError);
    }
    let quotient = if floor {
        (value_float / divisor_float).floor()
    } else {
        (value_float / divisor_float).trunc()
    };
    word(
        ctx,
        runtime,
        Number::Float(value_float - quotient * divisor_float),
    )
}

pub fn typed_mod(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    remainder(ctx, runtime, args, true)
}
pub fn typed_rem(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    remainder(ctx, runtime, args, false)
}
pub fn typed_gcd(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.as_slice().iter().try_fold(0i128, |value, arg| {
        gcd(value, integer(ctx, *arg)?).ok_or(ObjectError::TypeError)
    })?;
    word(ctx, runtime, Number::Integer(value))
}
pub fn typed_lcm(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.as_slice().iter().try_fold(1i128, |value, arg| {
        let next = integer(ctx, *arg)?;
        if value == 0 || next == 0 {
            Ok(0)
        } else {
            value
                .checked_div(gcd(value, next).ok_or(ObjectError::TypeError)?)
                .and_then(|value| value.checked_mul(next.checked_abs()?))
                .ok_or(ObjectError::TypeError)
        }
    })?;
    word(
        ctx,
        runtime,
        Number::Integer(value.checked_abs().ok_or(ObjectError::TypeError)?),
    )
}
fn integer_sqrt(value: i128) -> Option<i128> {
    let mut low = 0i128;
    let mut high = 1_i128.checked_shl(64)?;
    while low.checked_add(1)? < high {
        let middle = low.checked_add(high.checked_sub(low)?.checked_div(2)?)?;
        if middle <= value.checked_div(middle)? {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(low)
}
pub fn typed_isqrt(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = integer(ctx, args.required(0)?)?;
    if value < 0 {
        return Err(ObjectError::TypeError);
    }
    word(
        ctx,
        runtime,
        Number::Integer(integer_sqrt(value).ok_or(ObjectError::TypeError)?),
    )
}

#[cfg(test)]
mod tests {
    use super::{Number, exact_remainder, gcd};

    #[test]
    fn i128_min_boundaries_are_checked() {
        assert_eq!(gcd(i128::MIN, 0), None);
        assert_eq!(gcd(i128::MIN, -1), Some(1));
    }

    #[test]
    fn a_zero_divisor_has_no_exact_remainder() {
        for floor in [false, true] {
            assert!(exact_remainder(&Number::Integer(1), &Number::Integer(0), floor).is_none());
        }
    }

    #[test]
    fn remainder_handles_division_overflow_without_panicking() {
        assert!(matches!(
            exact_remainder(&Number::Integer(i128::MIN), &Number::Integer(-1), false),
            Some(Number::Integer(0))
        ));
        assert!(matches!(
            exact_remainder(&Number::Integer(i128::MIN), &Number::Integer(-1), true),
            Some(Number::Integer(0))
        ));
    }
}
