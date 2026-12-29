use super::HashTest;
use super::pathname::pathname_slot_pairs;
use crate::{
    ArrayElementType, ObjectError, ThreadContext, array_dimensions, array_offset,
    fold_character_code, get, simple_vector_ref, specialized_array_element_type,
    specialized_array_ref, string_length, string_ref, widetag,
};
use ncl_sys::Word;
use std::collections::HashSet;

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

/// Compare content, including distinct cyclic conses, arrays, and pathnames.
fn content_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    let mut pending = Vec::new();
    let mut seen = HashSet::new();
    let mut untracked_conses = 64;
    let mut next = Some((left, right, fold));
    while let Some((left, right, fold)) = next.take().or_else(|| pending.pop()) {
        if left == right || (fold && characters_equal(left, right)) {
            continue;
        }
        let left_array = ArrayView::new(ctx, left)?;
        let right_array = ArrayView::new(ctx, right)?;
        if let (Some(left_view), Some(right_view)) = (&left_array, &right_array) {
            if !fold && (left_view.kind != right_view.kind || left_view.kind == ArrayKind::Other) {
                return Ok(false);
            }
            if left_view.dimensions != right_view.dimensions {
                return Ok(false);
            }
            if !seen.insert((left.bits(), right.bits(), fold)) {
                continue;
            }
            for index in 0..left_view.total()? {
                pending.push((
                    array_element(ctx, left, index)?,
                    array_element(ctx, right, index)?,
                    fold,
                ));
            }
            continue;
        }
        if left_array.is_some() || right_array.is_some() {
            return Ok(false);
        }
        if left.is_cons() && right.is_cons() {
            if fold || untracked_conses == 0 {
                if !seen.insert((left.bits(), right.bits(), fold)) {
                    continue;
                }
            } else {
                untracked_conses -= 1;
            }
            pending.push((cons_part(ctx, left, 1)?, cons_part(ctx, right, 1)?, fold));
            pending.push((cons_part(ctx, left, 0)?, cons_part(ctx, right, 0)?, fold));
        } else if left.is_cons() || right.is_cons() {
            return Ok(false);
        } else if !numeric_equal(ctx, left, right, fold)? {
            let Some(slots) = pathname_slot_pairs(ctx, left, right)? else {
                return Ok(false);
            };
            if seen.insert((left.bits(), right.bits(), fold)) {
                // Pathname slots compare with EQUAL, under EQUALP too.
                pending.extend(
                    slots
                        .into_iter()
                        .rev()
                        .map(|(left, right)| (left, right, false)),
                );
            }
        }
    }
    Ok(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrayKind {
    String,
    Bits,
    Other,
}

struct ArrayView {
    dimensions: Vec<usize>,
    kind: ArrayKind,
}

fn array_slot(ctx: &ThreadContext, word: Word, slot: usize) -> Result<Word, ObjectError> {
    get(ctx, word, widetag::NON_SIMPLE_ARRAY, slot)
}

fn array_index(ctx: &ThreadContext, word: Word, slot: usize) -> Result<usize, ObjectError> {
    array_slot(ctx, word, slot)?
        .as_fixnum()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(ObjectError::Layout)
}

impl ArrayView {
    fn new(ctx: &ThreadContext, word: Word) -> Result<Option<Self>, ObjectError> {
        let tag = ncl_sys::object_widetag(&ctx.thread, word);
        if !matches!(
            tag,
            Some(
                widetag::STRING
                    | widetag::SIMPLE_VECTOR
                    | widetag::SPECIALIZED_ARRAY
                    | widetag::NON_SIMPLE_ARRAY
            )
        ) {
            return Ok(None);
        }
        let mut dimensions = array_dimensions(ctx, word)?;
        let element_type = if tag == Some(widetag::STRING) {
            ArrayElementType::Character
        } else if tag == Some(widetag::SIMPLE_VECTOR) {
            ArrayElementType::T
        } else if tag == Some(widetag::SPECIALIZED_ARRAY) {
            specialized_array_element_type(ctx, word)?
        } else {
            let rank = dimensions.len();
            let base = array_offset::DYNAMIC_BASE + rank;
            let flags = array_slot(ctx, word, base + 3)?
                .as_fixnum()
                .and_then(|n| u64::try_from(n).ok())
                .ok_or(ObjectError::Layout)?;
            if flags & array_offset::FLAG_HAS_FILL_POINTER != 0 {
                if rank != 1 {
                    return Err(ObjectError::Layout);
                }
                let fill = array_index(ctx, word, base)?;
                let dimension = dimensions.first_mut().ok_or(ObjectError::Layout)?;
                if fill > *dimension {
                    return Err(ObjectError::Layout);
                }
                *dimension = fill;
            }
            ArrayElementType::from_word(array_slot(ctx, word, array_offset::ELEMENT_TYPE)?)?
        };
        let kind = if dimensions.len() == 1 {
            match element_type {
                ArrayElementType::Character
                | ArrayElementType::BaseChar
                | ArrayElementType::Nil => ArrayKind::String,
                ArrayElementType::Bit => ArrayKind::Bits,
                ArrayElementType::T
                | ArrayElementType::Fixnum
                | ArrayElementType::Signed
                | ArrayElementType::Unsigned
                | ArrayElementType::SingleFloat
                | ArrayElementType::DoubleFloat => ArrayKind::Other,
            }
        } else {
            ArrayKind::Other
        };
        Ok(Some(Self { dimensions, kind }))
    }

    fn total(&self) -> Result<usize, ObjectError> {
        self.dimensions
            .iter()
            .try_fold(1_usize, |total, dim| total.checked_mul(*dim))
            .ok_or(ObjectError::Layout)
    }
}

fn array_element(
    ctx: &ThreadContext,
    mut word: Word,
    mut index: usize,
) -> Result<Word, ObjectError> {
    let mut seen = Vec::new();
    loop {
        match ncl_sys::object_widetag(&ctx.thread, word) {
            Some(widetag::STRING) => {
                return string_ref(ctx, word, index).map(|c| Word::character(u32::from(c)));
            }
            Some(widetag::SIMPLE_VECTOR) => return simple_vector_ref(ctx, word, index),
            Some(widetag::SPECIALIZED_ARRAY) => return specialized_array_ref(ctx, word, index),
            Some(widetag::NON_SIMPLE_ARRAY) => {
                if seen.contains(&word) {
                    return Err(ObjectError::Layout);
                }
                seen.push(word);
                let dims = array_dimensions(ctx, word)?;
                let total = dims
                    .iter()
                    .try_fold(1_usize, |n, d| n.checked_mul(*d))
                    .ok_or(ObjectError::Layout)?;
                if index >= total {
                    return Err(ObjectError::TypeError);
                }
                let base = array_offset::DYNAMIC_BASE + dims.len();
                index = index
                    .checked_add(array_index(ctx, word, base + 2)?)
                    .ok_or(ObjectError::Layout)?;
                word = array_slot(ctx, word, base + 1)?;
            }
            Some(_) | None => return Err(ObjectError::TypeError),
        }
    }
}

/// Whether both words are characters that differ at most in case.
fn characters_equal(left: Word, right: Word) -> bool {
    left.as_character()
        .zip(right.as_character())
        .is_some_and(|(left, right)| fold_character_code(left) == fold_character_code(right))
}

pub fn string_equal(ctx: &ThreadContext, word: Word, value: &str) -> bool {
    string_length(ctx, word).ok() == Some(value.chars().count())
        && value
            .chars()
            .enumerate()
            .all(|(index, character)| string_ref(ctx, word, index) == Ok(character))
}

/// The bits that identify a float among floats. With `fold`, the two zeros
/// have the same bits, as `=` does not tell them apart.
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

mod hash;
pub(super) use hash::{hash_key, string_hash};

fn cons_part(ctx: &ThreadContext, word: Word, slot: usize) -> Result<Word, ObjectError> {
    ncl_sys::read_cons_word(&ctx.thread, word, slot).ok_or(ObjectError::Storage(
        ncl_sys::StorageCondition::ThreadNotRegistered,
    ))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod collision_tests;
