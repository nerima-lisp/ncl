use super::{Real, word};
use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_bignum_from_limbs};
pub fn float_integer_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: f64,
) -> Result<Word, ObjectError> {
    if let Some(value) = float_to_i128(value) {
        return word(ctx, runtime, Real::Integer(value));
    }
    if !value.is_finite() {
        return Err(ObjectError::TypeError);
    }

    let bits = value.to_bits();
    let negative = bits >> 63 != 0;
    let exponent = i32::try_from((bits >> 52) & 0x7ff).map_err(|_| ObjectError::Layout)? - 1023;
    let shift = u32::try_from(exponent.checked_sub(52).ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)?;
    let limb_offset = usize::try_from(shift / 32).map_err(|_| ObjectError::TypeError)?;
    let bit_offset = shift % 32;
    let significand = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let bytes = significand.to_le_bytes();
    let (chunks, trailing_bytes) = bytes.as_chunks::<4>();
    if !trailing_bytes.is_empty() {
        return Err(ObjectError::Layout);
    }
    let [low_bytes, high_bytes] = chunks else {
        return Err(ObjectError::Layout);
    };
    let low = u32::from_le_bytes(*low_bytes);
    let high = u32::from_le_bytes(*high_bytes);
    let low_shifted = u64::from(low) << bit_offset;
    let high_shifted = u64::from(high) << bit_offset;
    let middle = (low_shifted >> 32)
        .checked_add(high_shifted)
        .ok_or(ObjectError::TypeError)?;
    let mask = u64::from(u32::MAX);
    let mut limbs = vec![0_u32; limb_offset];
    limbs.extend([
        u32::try_from(low_shifted & mask).map_err(|_| ObjectError::TypeError)?,
        u32::try_from(middle & mask).map_err(|_| ObjectError::TypeError)?,
        u32::try_from(middle >> 32).map_err(|_| ObjectError::TypeError)?,
    ]);
    while limbs.last().is_some_and(|limb| *limb == 0) {
        limbs.pop();
    }
    make_bignum_from_limbs(ctx, runtime, negative, &limbs).map(Into::into)
}
pub(super) fn float_to_i128(value: f64) -> Option<i128> {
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
