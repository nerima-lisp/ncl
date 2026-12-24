use super::number::{Number, args_numbers, bool_word, compare_real, number, numbers_equal, word};
use super::{Integer, ObjectError, Ordering, Runtime, ThreadContext, Word};
use ncl_object::{ObjectRef, classify_object};

fn comparison(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    cmp: impl Fn(Ordering) -> bool,
) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    for (&word, value) in args.iter().zip(ns.iter()) {
        if value.is_complex() {
            return Err(super::number::type_error(ctx, runtime, word, "REAL"));
        }
    }
    for pair in ns.windows(2) {
        let [left, right] = pair else { continue };
        let Some(ordering) = compare_real(left, right)? else {
            return Ok(Word::NIL);
        };
        if !cmp(ordering) {
            return Ok(Word::NIL);
        }
    }
    Ok(Word::TRUE)
}

pub fn equal(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    for pair in ns.windows(2) {
        let [left, right] = pair else { continue };
        if !numbers_equal(left, right)? {
            return Ok(Word::NIL);
        }
    }
    Ok(Word::TRUE)
}

pub fn eq(_: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let [left, right] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(bool_word(left == right))
}

fn eql_numbers(left: &Number, right: &Number) -> bool {
    match (left, right) {
        (Number::Integer(left), Number::Integer(right)) => left == right,
        (Number::BigInteger(left), Number::BigInteger(right)) => left.cmp(right).is_eq(),
        (Number::BigInteger(left), Number::Integer(right)) => {
            left.cmp(&Integer::from_i128(*right)).is_eq()
        }
        (Number::Integer(left), Number::BigInteger(right)) => {
            Integer::from_i128(*left).cmp(right).is_eq()
        }
        (Number::Ratio(left_n, left_d), Number::Ratio(right_n, right_d)) => {
            left_n.cmp(right_n).is_eq() && left_d.cmp(right_d).is_eq()
        }
        (Number::Float(left), Number::Float(right)) => left.to_bits() == right.to_bits(),
        (Number::Complex(left_r, left_i), Number::Complex(right_r, right_i)) => {
            left_r.to_bits() == right_r.to_bits() && left_i.to_bits() == right_i.to_bits()
        }
        (Number::ExactComplex(left), Number::ExactComplex(right)) => left
            .iter()
            .zip(right.iter())
            .all(|(left, right)| eql_numbers(left, right)),
        _ => false,
    }
}

/// Compare tagged words using Common Lisp EQL identity and numeric-value rules.
#[must_use]
pub fn eql_words(ctx: &ThreadContext, left: Word, right: Word) -> bool {
    if left == right {
        return true;
    }
    let left_ref = classify_object(ctx, left);
    let right_ref = classify_object(ctx, right);
    let numeric_pair = matches!(
        (left_ref, right_ref),
        (
            ObjectRef::Fixnum(_) | ObjectRef::Bignum(_),
            ObjectRef::Fixnum(_) | ObjectRef::Bignum(_),
        ) | (ObjectRef::Ratio(_), ObjectRef::Ratio(_))
            | (ObjectRef::DoubleFloat(_), ObjectRef::DoubleFloat(_))
            | (ObjectRef::Complex(_), ObjectRef::Complex(_))
    );
    if !numeric_pair {
        return false;
    }
    match (number(ctx, left), number(ctx, right)) {
        (Ok(left), Ok(right)) => eql_numbers(&left, &right),
        (Err(_), _) | (_, Err(_)) => false,
    }
}

/// Compare two real numbers by exact value, as `=` does. A complex number is
/// never equal to anything here; compare its parts instead.
///
/// # Errors
/// Returns an error if a word is not a number or cannot be read.
pub fn real_words_equal(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    Ok(compare_real(&number(ctx, left)?, &number(ctx, right)?)? == Some(Ordering::Equal))
}

pub fn eql(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let [left, right] = args else {
        return Err(ObjectError::TypeError);
    };
    Ok(bool_word(eql_words(ctx, *left, *right)))
}

pub fn not_equal(ctx: &ThreadContext, _: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    for (index, value) in ns.iter().enumerate() {
        for other in ns.iter().skip(index + 1) {
            if numbers_equal(value, other)? {
                return Ok(Word::NIL);
            }
        }
    }
    Ok(Word::TRUE)
}

pub fn less(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    comparison(ctx, runtime, args, |ordering| ordering == Ordering::Less)
}

pub fn greater(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    comparison(ctx, runtime, args, |ordering| ordering == Ordering::Greater)
}

pub fn less_equal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    comparison(ctx, runtime, args, |ordering| ordering != Ordering::Greater)
}

pub fn greater_equal(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<Word, ObjectError> {
    comparison(ctx, runtime, args, |ordering| ordering != Ordering::Less)
}

pub fn max(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    for (&word, value) in args.iter().zip(ns.iter()) {
        if value.is_complex() {
            return Err(super::number::type_error(ctx, runtime, word, "REAL"));
        }
    }
    let mut values = ns.into_iter();
    let mut value = values.next().ok_or(ObjectError::TypeError)?;
    for next in values {
        if compare_real(&next, &value)? == Some(Ordering::Greater) {
            value = next;
        }
    }
    word(ctx, runtime, value)
}

pub fn min(ctx: &mut ThreadContext, runtime: &Runtime, args: &[Word]) -> Result<Word, ObjectError> {
    let ns = args_numbers(ctx, args)?;
    for (&word, value) in args.iter().zip(ns.iter()) {
        if value.is_complex() {
            return Err(super::number::type_error(ctx, runtime, word, "REAL"));
        }
    }
    let mut values = ns.into_iter();
    let mut value = values.next().ok_or(ObjectError::TypeError)?;
    for next in values {
        if compare_real(&next, &value)? == Some(Ordering::Less) {
            value = next;
        }
    }
    word(ctx, runtime, value)
}
