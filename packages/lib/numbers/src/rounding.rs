//! Common Lisp rounding builtins.

use crate::arithmetic::{Required, diagnose_arguments};
use ncl_object::{BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word};
use ncl_sys::RootSlot;
use std::cell::Cell;

use crate::arithmetic::{
    Integer, Number, exact_parts, from_parts, real_number, require_nonzero_divisor, word,
};

fn with_rooted_word<T>(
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

fn integer_to_f64(value: i128) -> f64 {
    let bytes = value.unsigned_abs().to_le_bytes();
    let mut result = 0.0_f64;
    for limb_bytes in bytes.as_chunks::<4>().0.iter().rev() {
        result = result.mul_add(4_294_967_296.0, f64::from(u32::from_le_bytes(*limb_bytes)));
    }
    if value.is_negative() { -result } else { result }
}

const HALF: f64 = 0.5;

fn float_to_i128(value: f64) -> Option<i128> {
    const I128_MIN: f64 = -170_141_183_460_469_231_731_687_303_715_884_105_728.0;
    const I128_MAX_EXCLUSIVE: f64 = 170_141_183_460_469_231_731_687_303_715_884_105_728.0;
    if !value.is_finite() || !(I128_MIN..I128_MAX_EXCLUSIVE).contains(&value) {
        return None;
    }
    let bits = value.to_bits();
    let negative = bits >> 63 != 0;
    let exponent = i32::try_from((bits >> 52) & 0x7ff).ok()? - 1023;
    if exponent < 0 {
        return Some(0);
    }
    let mantissa = u128::from((bits & ((1_u64 << 52) - 1)) | (1_u64 << 52));
    let magnitude = if exponent < 52 {
        mantissa >> u32::try_from(52 - exponent).ok()?
    } else {
        mantissa.checked_shl(u32::try_from(exponent - 52).ok()?)?
    };
    if negative {
        if magnitude == 1_u128 << 127 {
            Some(i128::MIN)
        } else {
            i128::try_from(magnitude).ok()?.checked_neg()
        }
    } else {
        i128::try_from(magnitude).ok()
    }
}

fn exact_round(
    value: &Number,
    divisor: &Number,
    mode: u8,
) -> Result<Option<(Number, Number)>, ObjectError> {
    let (Some((value_n, value_d)), Some((divisor_n, divisor_d))) =
        (exact_parts(value), exact_parts(divisor))
    else {
        return Ok(None);
    };
    // value / divisor = numerator / denominator, and the remainder of that
    // integer division is scaled back by the product of both denominators.
    let numerator = value_n.mul(&divisor_d).ok_or(ObjectError::TypeError)?;
    let denominator = value_d.mul(&divisor_n).ok_or(ObjectError::TypeError)?;
    let scale = value_d.mul(&divisor_d).ok_or(ObjectError::TypeError)?;
    let (mut quotient, mut remainder) = numerator
        .div_trunc_rem(&denominator)
        .ok_or(ObjectError::TypeError)?;
    if mode == 0 {
        (quotient, remainder) = numerator
            .div_floor_rem(&denominator)
            .ok_or(ObjectError::TypeError)?;
    } else if mode == 1 {
        (quotient, remainder) = numerator
            .div_ceil_rem(&denominator)
            .ok_or(ObjectError::TypeError)?;
    } else if mode == 3 {
        let twice_remainder = remainder
            .abs()
            .mul(&Integer::from_i128(2))
            .ok_or(ObjectError::TypeError)?;
        let divisor_magnitude = denominator.abs();
        if twice_remainder.cmp(&divisor_magnitude).is_gt()
            || (twice_remainder.cmp(&divisor_magnitude).is_eq() && !quotient.is_even())
        {
            if numerator.is_negative() == denominator.is_negative() {
                quotient = quotient
                    .add(&Integer::from_i128(1))
                    .ok_or(ObjectError::TypeError)?;
                remainder = remainder.sub(&denominator).ok_or(ObjectError::TypeError)?;
            } else {
                quotient = quotient
                    .sub(&Integer::from_i128(1))
                    .ok_or(ObjectError::TypeError)?;
                remainder = remainder.add(&denominator).ok_or(ObjectError::TypeError)?;
            }
        }
    }
    Ok(Some((
        Number::from_integer(quotient),
        from_parts(remainder, scale)?,
    )))
}

fn float_quotient(value: f64, mode: u8) -> f64 {
    match mode {
        0 => value.floor(),
        1 => value.ceil(),
        2 => value.trunc(),
        _ => {
            let lower = value.floor();
            let fraction = value - lower;
            let Some(lower) = float_to_i128(lower) else {
                return value.round();
            };
            let round_down = fraction < HALF || (fraction == HALF && lower.unsigned_abs() % 2 == 0);
            if round_down {
                integer_to_f64(lower)
            } else {
                integer_to_f64(lower) + 1.0
            }
        }
    }
}

fn round(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
    mode: u8,
    float_result: bool,
) -> Result<Word, ObjectError> {
    let value = real_number(ctx, args.required(0)?)?;
    let divisor = match args.get(1) {
        Some(value) => real_number(ctx, value)?,
        None => Number::Integer(1),
    };
    require_nonzero_divisor(ctx, &divisor)?;
    let (quotient, remainder) = if let Some(result) = exact_round(&value, &divisor, mode)? {
        result
    } else {
        let divisor = divisor.to_f64()?;
        if divisor == 0.0 {
            return Err(ObjectError::TypeError);
        }
        let value = value.to_f64()?;
        let quotient = float_quotient(value / divisor, mode);
        (
            Number::Float(quotient),
            Number::Float(value - quotient * divisor),
        )
    };
    let mut remainder = word(ctx, runtime, remainder)?;
    with_rooted_word(ctx, &mut remainder, |ctx, remainder| {
        let result = match (float_result, quotient) {
            (true, quotient) => word(ctx, runtime, Number::Float(quotient.to_f64()?))?,
            (false, Number::Float(quotient)) => {
                crate::rational_float::float_integer_word(ctx, runtime, quotient)?
            }
            (false, quotient) => word(ctx, runtime, quotient)?,
        };
        values.set(&[result, *remainder]);
        Ok(result)
    })
}

macro_rules! typed_rounding {
    ($name:ident, $mode:expr, $float_result:expr) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let result = round(ctx, runtime, args, values, $mode, $float_result);
            diagnose_arguments(ctx, runtime, args.as_slice(), Required::Real, result)
        }
    };
}

typed_rounding!(typed_floor, 0, false);
typed_rounding!(typed_ceiling, 1, false);
typed_rounding!(typed_truncate, 2, false);
typed_rounding!(typed_round, 3, false);
typed_rounding!(typed_ffloor, 0, true);
typed_rounding!(typed_fceiling, 1, true);
typed_rounding!(typed_ftruncate, 2, true);
typed_rounding!(typed_fround, 3, true);
