use super::{ArrayKind, ArrayView, array_element, cons_part, double_key};
use crate::hash_table::HashTest;
use crate::hash_table::pathname::pathname_slots;
use crate::{ObjectError, ThreadContext, char_downcase, fold_character_code, widetag};
use ncl_sys::Word;
use std::collections::HashMap;

pub(in crate::hash_table) fn hash_key(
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
    content_hash_cached(ctx, word, fold, depth, &mut HashMap::new())
}

fn content_hash_cached(
    ctx: &ThreadContext,
    word: Word,
    fold: bool,
    depth: usize,
    memo: &mut HashMap<(u64, usize), u64>,
) -> Result<u64, ObjectError> {
    if depth > 64 {
        if word.as_character().is_some() || word.as_fixnum().is_some() {
            return atom_hash(ctx, word, fold);
        }
        return Ok(flat_array_hash(ctx, word, fold)?.unwrap_or(0));
    }
    if let Some(hash) = memo.get(&(word.bits(), depth)) {
        return Ok(*hash);
    }
    let hash = content_hash_compute(ctx, word, fold, depth, memo)?;
    memo.insert((word.bits(), depth), hash);
    Ok(hash)
}

fn content_hash_compute(
    ctx: &ThreadContext,
    word: Word,
    fold: bool,
    depth: usize,
    memo: &mut HashMap<(u64, usize), u64>,
) -> Result<u64, ObjectError> {
    if let Some(view) = ArrayView::new(ctx, word)? {
        if fold {
            let mut hash = dimensions_hash(&view.dimensions)?;
            for index in 0..view.total()? {
                hash = mix(
                    hash,
                    content_hash_cached(
                        ctx,
                        array_element(ctx, word, index)?,
                        true,
                        depth + 1,
                        memo,
                    )?,
                );
            }
            return Ok(hash);
        }
        if view.kind == ArrayKind::String {
            let mut hash = 0xcbf2_9ce4_8422_2325;
            for index in 0..view.total()? {
                let code = array_element(ctx, word, index)?
                    .as_character()
                    .and_then(char::from_u32)
                    .ok_or(ObjectError::Layout)?;
                update_string_hash(&mut hash, code, false);
            }
            return Ok(hash);
        }
        if view.kind == ArrayKind::Bits {
            let mut hash = 0_u64;
            for index in 0..view.total()? {
                hash = mix(
                    hash,
                    atom_hash(ctx, array_element(ctx, word, index)?, false)?,
                );
            }
            return Ok(hash);
        }
        return atom_hash(ctx, word, false);
    }
    if word.is_cons() {
        let car = content_hash_cached(ctx, cons_part(ctx, word, 0)?, fold, depth + 1, memo)?;
        let cdr = content_hash_cached(ctx, cons_part(ctx, word, 1)?, fold, depth + 1, memo)?;
        return Ok(mix(mix(0xcbf2_9ce4_8422_2325, car), cdr));
    }
    if let Some(slots) = pathname_slots(ctx, word)? {
        return slots.into_iter().try_fold(0, |hash: u64, slot| {
            Ok(mix(
                hash,
                content_hash_cached(ctx, slot, fold, depth + 1, memo)?,
            ))
        });
    }
    atom_hash(ctx, word, fold)
}

const fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x0100_0000_01b3)
}

fn dimensions_hash(dimensions: &[usize]) -> Result<u64, ObjectError> {
    dimensions
        .iter()
        .try_fold(0xcbf2_9ce4_8422_2325, |hash, dimension| {
            let dimension = u64::try_from(*dimension).map_err(|_| ObjectError::Layout)?;
            Ok(mix(hash, dimension))
        })
}

fn flat_array_hash(
    ctx: &ThreadContext,
    word: Word,
    fold: bool,
) -> Result<Option<u64>, ObjectError> {
    let Some(view) = ArrayView::new(ctx, word)? else {
        return Ok(None);
    };
    if !fold && view.kind == ArrayKind::Other {
        return Ok(None);
    }
    let mut hash = if fold {
        dimensions_hash(&view.dimensions)?
    } else if view.kind == ArrayKind::String {
        0xcbf2_9ce4_8422_2325
    } else {
        0
    };
    for index in 0..view.total()? {
        let value = array_element(ctx, word, index)?;
        if fold {
            if value.as_character().is_none() && value.as_fixnum().is_none() {
                return Ok(None);
            }
            hash = mix(hash, atom_hash(ctx, value, true)?);
        } else if view.kind == ArrayKind::String {
            let code = value
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)?;
            update_string_hash(&mut hash, code, false);
        } else {
            hash = mix(hash, atom_hash(ctx, value, false)?);
        }
    }
    Ok(Some(hash))
}

/// The hash of a number by its type and value, and of any other object by its
/// identity. With `fold`, the two zeros of a float hash alike, and so do
/// characters that differ only in case.
fn atom_hash(ctx: &ThreadContext, word: Word, fold: bool) -> Result<u64, ObjectError> {
    if let Some(hash) = numeric_hash(ctx, word, fold)? {
        return Ok(hash);
    }
    let key = match word.as_character() {
        Some(code) if fold => Word::character(fold_character_code(code)),
        Some(_) | None => word,
    };
    Ok(crate::hash_table::sxhash(key))
}

pub(in crate::hash_table) fn string_hash(value: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for character in value.chars() {
        update_string_hash(&mut hash, character, false);
    }
    hash
}

fn update_string_hash(hash: &mut u64, character: char, fold: bool) {
    let character = if fold {
        char_downcase(character)
    } else {
        character
    };
    *hash = (*hash ^ u64::from(u32::from(character))).wrapping_mul(0x0100_0000_01b3);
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
        Some(_) | None => None,
    })
}
