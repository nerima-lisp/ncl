//! Common Lisp remainder, divisor, and integer-root builtins.

use crate::arithmetic::{Required, diagnose_arguments};
use ncl_object::{BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word};

use crate::arithmetic::{
    Integer, Number, arbitrary_integer, arbitrary_integer_word, exact_parts, from_parts, gcd,
    real_number, require_nonzero_divisor, word,
};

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
    let result = remainder(ctx, runtime, args, true);
    diagnose_arguments(ctx, runtime, args.as_slice(), Required::Real, result)
}
pub fn typed_rem(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let result = remainder(ctx, runtime, args, false);
    diagnose_arguments(ctx, runtime, args.as_slice(), Required::Real, result)
}
pub fn typed_gcd(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let result = gcd_of(ctx, runtime, args);
    diagnose_arguments(ctx, runtime, args.as_slice(), Required::Integer, result)
}

fn gcd_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let value = args
        .as_slice()
        .iter()
        .try_fold(Integer::from_i128(0), |value, arg| {
            gcd(value, arbitrary_integer(ctx, *arg)?).ok_or(ObjectError::Layout)
        })?;
    arbitrary_integer_word(ctx, runtime, value)
}
pub fn typed_lcm(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let result = lcm_of(ctx, runtime, args);
    diagnose_arguments(ctx, runtime, args.as_slice(), Required::Integer, result)
}

fn lcm_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let value = args.as_slice().iter().try_fold(
        Integer::from_i128(1),
        |value, arg| -> Result<_, ObjectError> {
            let next = arbitrary_integer(ctx, *arg)?;
            if value.is_zero() || next.is_zero() {
                return Ok(Integer::from_i128(0));
            }
            let divisor = gcd(value.clone(), next.clone()).ok_or(ObjectError::Layout)?;
            let (quotient, _) = value.div_trunc_rem(&divisor).ok_or(ObjectError::Layout)?;
            quotient.mul(&next.abs()).ok_or(ObjectError::Layout)
        },
    )?;
    arbitrary_integer_word(ctx, runtime, value)
}
pub fn typed_isqrt(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = arbitrary_integer(ctx, args.required(0)?)?;
    if value.is_negative() {
        return Err(ObjectError::TypeError);
    }
    let root = value.isqrt().ok_or(ObjectError::Layout)?;
    arbitrary_integer_word(ctx, runtime, root)
}

#[cfg(test)]
mod tests {
    use super::{Number, exact_remainder};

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
