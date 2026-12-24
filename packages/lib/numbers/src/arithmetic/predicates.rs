use super::number::compare_real;
use super::number::type_error;
use super::{
    Number, ObjectError, Ordering, Runtime, ThreadContext, Word, arbitrary_integer, bool_word,
    integer_argument, number, number_argument,
};

pub fn numberp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(
        number(ctx, *args.first().ok_or(ObjectError::TypeError)?).is_ok(),
    ))
}
pub fn integerp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(
        arbitrary_integer(ctx, *args.first().ok_or(ObjectError::TypeError)?).is_ok(),
    ))
}
pub fn rationalp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(matches!(
        number(ctx, *args.first().ok_or(ObjectError::TypeError)?),
        Ok(Number::Integer(_) | Number::BigInteger(_) | Number::Ratio(_, _))
    )))
}
pub fn floatp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(matches!(
        number(ctx, *args.first().ok_or(ObjectError::TypeError)?),
        Ok(Number::Float(_))
    )))
}
pub fn realp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(matches!(
        number(ctx, *args.first().ok_or(ObjectError::TypeError)?),
        Ok(Number::Integer(_) | Number::BigInteger(_) | Number::Ratio(_, _) | Number::Float(_))
    )))
}
pub fn complexp(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    Ok(bool_word(
        number(ctx, *args.first().ok_or(ObjectError::TypeError)?)
            .is_ok_and(|value| value.is_complex()),
    ))
}

pub fn zerop(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let value = number_argument(ctx, runtime, *args.first().ok_or(ObjectError::TypeError)?)?;
    Ok(bool_word(value.is_zero()))
}

pub fn plusp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = *args.first().ok_or(ObjectError::TypeError)?;
    let value = number_argument(ctx, runtime, word)?;
    if value.is_complex() {
        return Err(type_error(ctx, runtime, word, "REAL"));
    }
    Ok(bool_word(
        compare_real(&value, &Number::Integer(0))? == Some(Ordering::Greater),
    ))
}

pub fn minusp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let word = *args.first().ok_or(ObjectError::TypeError)?;
    let value = number_argument(ctx, runtime, word)?;
    if value.is_complex() {
        return Err(type_error(ctx, runtime, word, "REAL"));
    }
    Ok(bool_word(
        compare_real(&value, &Number::Integer(0))? == Some(Ordering::Less),
    ))
}

pub fn evenp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    Ok(bool_word(
        integer_argument(ctx, runtime, *args.first().ok_or(ObjectError::TypeError)?)?.is_even(),
    ))
}

pub fn oddp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    Ok(bool_word(
        !integer_argument(ctx, runtime, *args.first().ok_or(ObjectError::TypeError)?)?.is_even(),
    ))
}
