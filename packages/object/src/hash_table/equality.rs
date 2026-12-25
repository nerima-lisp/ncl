use super::HashTest;
use super::pathname::{pathname_slots, pathnames_equal};
use crate::{ObjectError, ThreadContext, string_length, string_ref, widetag};
use ncl_sys::Word;

/// CL `eql`: identity, or numbers of the same type and value.
///
/// # Errors
///
/// Returns an error when a number cannot be read.
pub fn eql(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    equal(ctx, HashTest::Eql, left, right)
}

pub(super) fn equal(
    ctx: &ThreadContext,
    test: HashTest,
    left: Word,
    right: Word,
) -> Result<bool, ObjectError> {
    match test {
        HashTest::Eq => Ok(left == right),
        HashTest::Eql => numeric_equal(ctx, left, right, false),
        HashTest::Equal => content_equal(ctx, left, right, false),
        HashTest::Equalp => content_equal(ctx, left, right, true),
    }
}

/// Compares conses on a heap worklist, so length and nesting depth are
/// unbounded; distinct circular keys do not terminate.
fn content_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    let mut pending = Vec::new();
    let mut next = Some((left, right));
    while let Some((left, right)) = next.take().or_else(|| pending.pop()) {
        if left == right
            || strings_equal(ctx, left, right, fold)?
            || (fold && characters_equal(left, right))
        {
            continue;
        }
        if left.is_cons() && right.is_cons() {
            pending.push((cons_part(ctx, left, 1)?, cons_part(ctx, right, 1)?));
            pending.push((cons_part(ctx, left, 0)?, cons_part(ctx, right, 0)?));
        } else if left.is_cons()
            || right.is_cons()
            || !(numeric_equal(ctx, left, right, fold)? || pathnames_equal(ctx, left, right)?)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn strings_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    if ncl_sys::object_widetag(&ctx.thread, left) != Some(widetag::STRING)
        || ncl_sys::object_widetag(&ctx.thread, right) != Some(widetag::STRING)
    {
        return Ok(false);
    }
    let length = string_length(ctx, left)?;
    if length != string_length(ctx, right)? {
        return Ok(false);
    }
    for index in 0..length {
        let left_char = string_ref(ctx, left, index)?;
        let right_char = string_ref(ctx, right, index)?;
        if (if fold {
            left_char.to_ascii_uppercase()
        } else {
            left_char
        }) != (if fold {
            right_char.to_ascii_uppercase()
        } else {
            right_char
        }) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether both words are characters that differ at most in case.
fn characters_equal(left: Word, right: Word) -> bool {
    left.as_character()
        .zip(right.as_character())
        .is_some_and(|(left, right)| fold_character(left) == fold_character(right))
}

fn fold_character(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |character| u32::from(character.to_ascii_uppercase()))
}

pub fn string_equal(ctx: &ThreadContext, word: Word, value: &str) -> bool {
    string_length(ctx, word).ok() == Some(value.chars().count())
        && value
            .chars()
            .enumerate()
            .all(|(index, character)| string_ref(ctx, word, index) == Ok(character))
}

/// The bits that identify a float. `EQUALP` compares numbers with `=`, which
/// does not tell the two zeros apart.
fn double_key(ctx: &ThreadContext, word: Word, fold: bool) -> Result<u64, ObjectError> {
    let value = crate::double_value(ctx, crate::DoubleFloat::from_word(word))?;
    Ok(if fold && value == 0.0 { 0.0 } else { value }.to_bits())
}

fn numeric_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    // The parts of a ratio or complex may be immediate.
    if left == right {
        return Ok(true);
    }
    let tag = ncl_sys::object_widetag(&ctx.thread, left);
    if tag != ncl_sys::object_widetag(&ctx.thread, right) {
        return Ok(false);
    }
    Ok(match tag {
        Some(widetag::BIGNUM) => {
            crate::bignum_sign(ctx, crate::Bignum::from_word(left))?
                == crate::bignum_sign(ctx, crate::Bignum::from_word(right))?
                && crate::bignum_limbs(ctx, crate::Bignum::from_word(left))?
                    == crate::bignum_limbs(ctx, crate::Bignum::from_word(right))?
        }
        Some(widetag::DOUBLE_FLOAT) => {
            double_key(ctx, left, fold)? == double_key(ctx, right, fold)?
        }
        Some(widetag::RATIO) => {
            numeric_equal(
                ctx,
                crate::ratio_numerator(ctx, crate::Ratio::from_word(left))?,
                crate::ratio_numerator(ctx, crate::Ratio::from_word(right))?,
                fold,
            )? && numeric_equal(
                ctx,
                crate::ratio_denominator(ctx, crate::Ratio::from_word(left))?,
                crate::ratio_denominator(ctx, crate::Ratio::from_word(right))?,
                fold,
            )?
        }
        Some(widetag::COMPLEX) => {
            numeric_equal(
                ctx,
                crate::complex_real(ctx, crate::Complex::from_word(left))?,
                crate::complex_real(ctx, crate::Complex::from_word(right))?,
                fold,
            )? && numeric_equal(
                ctx,
                crate::complex_imag(ctx, crate::Complex::from_word(left))?,
                crate::complex_imag(ctx, crate::Complex::from_word(right))?,
                fold,
            )?
        }
        _ => false,
    })
}

pub(super) fn hash_key(
    ctx: &ThreadContext,
    test: HashTest,
    word: Word,
) -> Result<u64, ObjectError> {
    match test {
        HashTest::Eq => Ok(crate::hash_table::sxhash(word)),
        HashTest::Eql => atom_hash(ctx, word, false),
        HashTest::Equal => content_hash(ctx, word, false, 0),
        HashTest::Equalp => content_hash(ctx, word, true, 0),
    }
}

fn content_hash(
    ctx: &ThreadContext,
    word: Word,
    fold: bool,
    depth: usize,
) -> Result<u64, ObjectError> {
    if depth > 64 {
        return Ok(0);
    }
    if ncl_sys::object_widetag(&ctx.thread, word) == Some(widetag::STRING) {
        let mut hash = 0xcbf2_9ce4_8422_2325;
        for index in 0..string_length(ctx, word)? {
            update_string_hash(&mut hash, string_ref(ctx, word, index)?, fold);
        }
        return Ok(hash);
    }
    if word.is_cons() {
        return Ok(
            content_hash(ctx, cons_part(ctx, word, 0)?, fold, depth + 1)?.rotate_left(7)
                ^ content_hash(ctx, cons_part(ctx, word, 1)?, fold, depth + 1)?,
        );
    }
    if let Some(slots) = pathname_slots(ctx, word)? {
        return slots.into_iter().try_fold(0, |hash: u64, slot| {
            Ok(hash.rotate_left(7) ^ content_hash(ctx, slot, fold, depth + 1)?)
        });
    }
    atom_hash(ctx, word, fold)
}

/// The hash of a number by its value, and of any other object by its identity.
/// With `fold`, characters that differ only in case hash alike.
fn atom_hash(ctx: &ThreadContext, word: Word, fold: bool) -> Result<u64, ObjectError> {
    if let Some(hash) = numeric_hash(ctx, word, fold)? {
        return Ok(hash);
    }
    let key = match word.as_character() {
        Some(code) if fold => Word::character(fold_character(code)),
        Some(_) | None => word,
    };
    Ok(crate::hash_table::sxhash(key))
}

pub(super) fn string_hash(value: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for character in value.chars() {
        update_string_hash(&mut hash, character, false);
    }
    hash
}

fn update_string_hash(hash: &mut u64, character: char, fold: bool) {
    let character = if fold {
        character.to_ascii_uppercase()
    } else {
        character
    };
    *hash = (*hash ^ u64::from(u32::from(character))).wrapping_mul(0x0100_0000_01b3);
}

fn cons_part(ctx: &ThreadContext, word: Word, slot: usize) -> Result<Word, ObjectError> {
    ncl_sys::read_cons_word(&ctx.thread, word, slot).ok_or(ObjectError::Storage(
        ncl_sys::StorageCondition::ThreadNotRegistered,
    ))
}

fn numeric_hash(ctx: &ThreadContext, word: Word, fold: bool) -> Result<Option<u64>, ObjectError> {
    Ok(match ncl_sys::object_widetag(&ctx.thread, word) {
        Some(widetag::BIGNUM) => Some(
            crate::bignum_limbs(ctx, crate::Bignum::from_word(word))?
                .into_iter()
                .fold(
                    u64::from(crate::bignum_sign(ctx, crate::Bignum::from_word(word))?),
                    |hash, limb| hash.rotate_left(5) ^ u64::from(limb),
                ),
        ),
        Some(widetag::DOUBLE_FLOAT) => Some(double_key(ctx, word, fold)?),
        Some(widetag::RATIO) => Some(
            content_hash(
                ctx,
                crate::ratio_numerator(ctx, crate::Ratio::from_word(word))?,
                fold,
                0,
            )? ^ content_hash(
                ctx,
                crate::ratio_denominator(ctx, crate::Ratio::from_word(word))?,
                fold,
                0,
            )?
            .rotate_left(11),
        ),
        Some(widetag::COMPLEX) => Some(
            content_hash(
                ctx,
                crate::complex_real(ctx, crate::Complex::from_word(word))?,
                fold,
                0,
            )? ^ content_hash(
                ctx,
                crate::complex_imag(ctx, crate::Complex::from_word(word))?,
                fold,
                0,
            )?
            .rotate_left(11),
        ),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::{equal, hash_key, string_equal, string_hash};
    use crate::hash_table::HashTest;
    use crate::{
        Runtime, ThreadContext, make_bignum_from_i128, make_complex, make_cons, make_double,
        make_ratio, make_string,
    };
    use ncl_sys::Word;

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "The test unwraps successful setup calls to assert string equality behavior."
    )]
    fn string_equal_compares_content_against_a_lisp_string() {
        let runtime = Runtime::new().unwrap();
        let mut context = ThreadContext::new();
        context.register(&runtime).unwrap();
        let word = make_string(&mut context, &runtime, &['A', 'B', 'C']).unwrap();

        assert!(!string_equal(&context, Word::fixnum(1), "1"));
        assert!(!string_equal(&context, word, "AB"));
        assert!(!string_equal(&context, word, "ABD"));
        assert!(string_equal(&context, word, "ABC"));
        assert_eq!(
            hash_key(&context, HashTest::Equal, word),
            Ok(string_hash("ABC"))
        );
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "The test unwraps successful equality operations to assert their values."
    )]
    fn equality_and_hashing_cover_strings_and_numbers() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut context = ThreadContext::new();
        context
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let left_string = make_string(&mut context, &runtime, &['a', 'b']).unwrap_or(Word::NIL);
        let right_string = make_string(&mut context, &runtime, &['A', 'B']).unwrap_or(Word::NIL);
        assert!(!equal(&context, HashTest::Equal, left_string, right_string).unwrap());
        assert!(equal(&context, HashTest::Equalp, left_string, right_string).unwrap());
        assert!(!equal(&context, HashTest::Equalp, left_string, Word::NIL).unwrap());
        let bignum = make_bignum_from_i128(&mut context, &runtime, 1_234_567_890_123)
            .map_or(Word::NIL, Into::into);
        let same_bignum = make_bignum_from_i128(&mut context, &runtime, 1_234_567_890_123)
            .map_or(Word::NIL, Into::into);
        let double = make_double(&mut context, &runtime, 2.5).map_or(Word::NIL, Into::into);
        let same_double = make_double(&mut context, &runtime, 2.5).map_or(Word::NIL, Into::into);
        let ratio =
            make_ratio(&mut context, &runtime, bignum, double).map_or(Word::NIL, Into::into);
        let same_ratio = make_ratio(&mut context, &runtime, same_bignum, same_double)
            .map_or(Word::NIL, Into::into);
        let complex =
            make_complex(&mut context, &runtime, ratio, bignum).map_or(Word::NIL, Into::into);
        let same_complex = make_complex(&mut context, &runtime, same_ratio, same_bignum)
            .map_or(Word::NIL, Into::into);
        for (left, right) in [
            (bignum, same_bignum),
            (double, same_double),
            (ratio, same_ratio),
            (complex, same_complex),
        ] {
            assert!(equal(&context, HashTest::Eql, left, right).unwrap());
            assert_eq!(
                hash_key(&context, HashTest::Eql, left),
                hash_key(&context, HashTest::Eql, right)
            );
        }
        assert!(equal(&context, HashTest::Equal, ratio, same_ratio).unwrap());
        assert!(equal(&context, HashTest::Equalp, complex, same_complex).unwrap());
        assert_eq!(
            hash_key(&context, HashTest::Equal, complex),
            hash_key(&context, HashTest::Equal, same_complex)
        );

        let left_cons = make_cons(&mut context, &runtime, left_string, ratio).unwrap_or(Word::NIL);
        let right_cons =
            make_cons(&mut context, &runtime, right_string, same_ratio).unwrap_or(Word::NIL);
        assert!(equal(&context, HashTest::Equalp, left_cons, right_cons).unwrap());
        assert_eq!(
            hash_key(&context, HashTest::Equalp, left_cons),
            hash_key(&context, HashTest::Equalp, right_cons)
        );
        assert_eq!(
            hash_key(&context, HashTest::Eq, Word::fixnum(4)),
            Ok(crate::hash_table::sxhash(Word::fixnum(4)))
        );
    }
}
