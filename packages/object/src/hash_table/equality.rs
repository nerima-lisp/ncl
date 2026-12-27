use super::HashTest;
use super::pathname::{pathname_slots, pathnames_equal};
use crate::{
    ArrayElementType, ObjectError, ThreadContext, array_dimensions, array_offset, char_downcase,
    fold_character_code, get, simple_vector_ref, specialized_array_element_type,
    specialized_array_ref, string_length, string_ref, widetag,
};
use ncl_sys::Word;
use std::collections::{HashMap, HashSet};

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

fn content_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    let mut pending = Vec::new();
    let mut seen = HashSet::new();
    let mut next = Some((left, right));
    while let Some((left, right)) = next.take().or_else(|| pending.pop()) {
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
            if !seen.insert((left.bits(), right.bits())) {
                continue;
            }
            for index in 0..left_view.total()? {
                pending.push((
                    array_element(ctx, left, index)?,
                    array_element(ctx, right, index)?,
                ));
            }
            continue;
        }
        if left_array.is_some() || right_array.is_some() {
            return Ok(false);
        }
        if left.is_cons() && right.is_cons() {
            if fold && !seen.insert((left.bits(), right.bits())) {
                continue;
            }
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
                if fill > dimensions[0] {
                    return Err(ObjectError::Layout);
                }
                dimensions[0] = fill;
            }
            ArrayElementType::from_word(array_slot(ctx, word, array_offset::ELEMENT_TYPE)?)?
        };
        let kind = if dimensions.len() == 1 {
            match element_type {
                ArrayElementType::Character
                | ArrayElementType::BaseChar
                | ArrayElementType::Nil => ArrayKind::String,
                ArrayElementType::Bit => ArrayKind::Bits,
                _ => ArrayKind::Other,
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
            _ => return Err(ObjectError::TypeError),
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
        return Ok(0);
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
            if depth >= 4 {
                return Ok(0);
            }
            let mut hash = view
                .dimensions
                .iter()
                .fold(0xcbf2_9ce4_8422_2325_u64, |h, d| {
                    h.rotate_left(7) ^ *d as u64
                });
            let total = view.total()?;
            let limit = if depth == 0 { total } else { total.min(16) };
            for index in 0..limit {
                hash = hash.rotate_left(7)
                    ^ content_hash_cached(
                        ctx,
                        array_element(ctx, word, index)?,
                        true,
                        depth + 1,
                        memo,
                    )?;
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
                hash =
                    hash.rotate_left(7) ^ atom_hash(ctx, array_element(ctx, word, index)?, false)?;
            }
            return Ok(hash);
        }
        return atom_hash(ctx, word, false);
    }
    if word.is_cons() {
        return Ok(
            content_hash_cached(ctx, cons_part(ctx, word, 0)?, fold, depth + 1, memo)?
                .rotate_left(7)
                ^ content_hash_cached(ctx, cons_part(ctx, word, 1)?, fold, depth + 1, memo)?,
        );
    }
    if let Some(slots) = pathname_slots(ctx, word)? {
        return slots.into_iter().try_fold(0, |hash: u64, slot| {
            Ok(hash.rotate_left(7) ^ content_hash_cached(ctx, slot, fold, depth + 1, memo)?)
        });
    }
    atom_hash(ctx, word, fold)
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

pub(super) fn string_hash(value: &str) -> u64 {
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
        ArrayElementType, ObjectError, Runtime, ThreadContext, allocate, array_offset,
        make_bignum_from_i128, make_complex, make_cons, make_double, make_ratio,
        make_simple_vector, make_specialized_array, make_string, put, simple_vector_set, widetag,
    };
    use ncl_sys::Word;

    #[test]
    fn equalp_hash_uses_the_tail_of_a_top_level_vector() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let mut elements = [Word::fixnum(1); 32];
        let left = make_simple_vector(&mut ctx, &runtime, &elements)?;
        elements[31] = Word::fixnum(2);
        let right = make_simple_vector(&mut ctx, &runtime, &elements)?;
        assert_ne!(
            hash_key(&ctx, HashTest::Equalp, left)?,
            hash_key(&ctx, HashTest::Equalp, right)?
        );
        Ok(())
    }

    #[test]
    fn equalp_hash_distinguishes_many_large_vector_tails() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let mut hashes = std::collections::HashSet::new();
        let mut elements = [Word::fixnum(1); 256];
        for tail in 0..128 {
            elements[255] = Word::fixnum(tail);
            let vector = make_simple_vector(&mut ctx, &runtime, &elements)?;
            assert!(hashes.insert(hash_key(&ctx, HashTest::Equalp, vector)?));
        }
        Ok(())
    }

    #[test]
    fn equal_arrays_have_identical_hashes() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let text = make_string(&mut ctx, &runtime, &['A'])?;
        let vector = make_simple_vector(&mut ctx, &runtime, &[Word::character(u32::from('a'))])?;
        let storage = make_simple_vector(
            &mut ctx,
            &runtime,
            &[Word::character(u32::from('A')), Word::NIL],
        )?;
        let filled = allocate(
            &mut ctx,
            &runtime,
            widetag::NON_SIMPLE_ARRAY,
            array_offset::DYNAMIC_BASE + 5,
        )?;
        for (slot, value) in [
            (array_offset::ELEMENT_TYPE, ArrayElementType::T.as_word()),
            (array_offset::RANK, Word::fixnum(1)),
            (array_offset::DYNAMIC_BASE, Word::fixnum(2)),
            (array_offset::DYNAMIC_BASE + 1, Word::fixnum(1)),
            (array_offset::DYNAMIC_BASE + 2, storage),
            (array_offset::DYNAMIC_BASE + 3, Word::fixnum(0)),
            (array_offset::DYNAMIC_BASE + 4, Word::fixnum(2)),
        ] {
            put(&mut ctx, filled, slot, value)?;
        }
        let expected = hash_key(&ctx, HashTest::Equalp, text)?;
        assert_eq!(hash_key(&ctx, HashTest::Equalp, vector)?, expected);
        assert_eq!(hash_key(&ctx, HashTest::Equalp, filled)?, expected);
        put(
            &mut ctx,
            filled,
            array_offset::ELEMENT_TYPE,
            ArrayElementType::Character.as_word(),
        )?;
        assert_eq!(
            hash_key(&ctx, HashTest::Equal, text)?,
            hash_key(&ctx, HashTest::Equal, filled)?
        );
        let bit = [Word::fixnum(1), Word::fixnum(0)];
        let packed = make_specialized_array(&mut ctx, &runtime, ArrayElementType::Bit, &bit)?;
        let general = make_simple_vector(&mut ctx, &runtime, &bit)?;
        assert_eq!(
            hash_key(&ctx, HashTest::Equalp, packed)?,
            hash_key(&ctx, HashTest::Equalp, general)?
        );
        simple_vector_set(&mut ctx, storage, 0, bit[0])?;
        simple_vector_set(&mut ctx, storage, 1, bit[1])?;
        put(
            &mut ctx,
            filled,
            array_offset::ELEMENT_TYPE,
            ArrayElementType::Bit.as_word(),
        )?;
        put(
            &mut ctx,
            filled,
            array_offset::DYNAMIC_BASE + 1,
            Word::fixnum(2),
        )?;
        assert_eq!(
            hash_key(&ctx, HashTest::Equal, packed)?,
            hash_key(&ctx, HashTest::Equal, filled)?
        );
        ctx.thread_access()
            .set_fail_allocation_after_for_test(0)
            .map_err(ObjectError::Storage)?;
        assert!(equal(&ctx, HashTest::Equalp, packed, general)?);
        assert_eq!(
            hash_key(&ctx, HashTest::Equalp, packed)?,
            hash_key(&ctx, HashTest::Equalp, general)?
        );
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)
            .map_err(ObjectError::Storage)?;
        Ok(())
    }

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
