//! The hash code behind `SXHASH`: `EQUAL` objects get the same code.

use ncl_arrays::{array_element_type, array_has_fill_pointer_p, array_row_major_ref, fill_pointer};
use ncl_object::{
    ArrayElementType, Bignum, Complex, DoubleFloat, ObjectError, ObjectRef, Ratio, ThreadContext,
    Word, array_dimensions, bignum_limbs, bignum_sign, car, cdr, classify_object, complex_imag,
    complex_real, double_value, ratio_denominator, ratio_numerator, string_length, string_ref,
    symbol_name,
};

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 1024;
const SEED: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0100_0000_01b3;
/// Shared by every object `EQUAL` compares by identity. An address-based code
/// would change when the collector moves the object.
const IDENTITY: u64 = 0x9e37_79b9;

pub fn similarity_hash(ctx: &ThreadContext, word: Word) -> Result<u64, ObjectError> {
    let mut nodes = MAX_NODES;
    hash_at(ctx, word, 0, &mut nodes)
}

const fn mix(hash: u64, part: u64) -> u64 {
    (hash.rotate_left(5) ^ part).wrapping_mul(PRIME)
}

fn hash_at(
    ctx: &ThreadContext,
    word: Word,
    depth: usize,
    nodes: &mut usize,
) -> Result<u64, ObjectError> {
    if depth > MAX_DEPTH || *nodes == 0 {
        return Ok(SEED);
    }
    *nodes -= 1;
    if word == Word::NIL {
        return Ok(SEED);
    }
    if word.is_cons() {
        return pair_hash(ctx, car(ctx, word)?, cdr(ctx, word)?, depth, nodes);
    }
    Ok(match classify_object(ctx, word) {
        ObjectRef::Fixnum(_) | ObjectRef::Character(_) => ncl_hash_tables::sxhash(word),
        ObjectRef::Symbol(_) => string_hash(ctx, symbol_name(ctx, word)?)?,
        ObjectRef::String(_) => string_hash(ctx, word)?,
        ObjectRef::SpecializedArray(_) | ObjectRef::Array(_) => vector_hash(ctx, word)?,
        ObjectRef::Bignum(_) => {
            let number = Bignum::from_word(word);
            bignum_limbs(ctx, number)?
                .into_iter()
                .fold(u64::from(bignum_sign(ctx, number)?), |hash, limb| {
                    mix(hash, u64::from(limb))
                })
        }
        ObjectRef::DoubleFloat(_) => {
            let value = double_value(ctx, DoubleFloat::from_word(word))?;
            if value == 0.0 { 0.0 } else { value }.to_bits()
        }
        ObjectRef::Ratio(_) => {
            let number = Ratio::from_word(word);
            let numerator = ratio_numerator(ctx, number)?;
            pair_hash(
                ctx,
                numerator,
                ratio_denominator(ctx, number)?,
                depth,
                nodes,
            )?
        }
        ObjectRef::Complex(_) => {
            let number = Complex::from_word(word);
            let real = complex_real(ctx, number)?;
            pair_hash(ctx, real, complex_imag(ctx, number)?, depth, nodes)?
        }
        ObjectRef::Instance(_) => match ncl_object::hash_table::pathname_slots(ctx, word)? {
            Some(slots) => slots.into_iter().try_fold(SEED, |hash, slot| {
                Ok::<_, ObjectError>(mix(hash, hash_at(ctx, slot, depth + 1, nodes)?))
            })?,
            None => IDENTITY,
        },
        // check-added-lines: allow(wildcard) ObjectRef is non_exhaustive; the other kinds are EQUAL only when identical.
        _ => IDENTITY,
    })
}

fn pair_hash(
    ctx: &ThreadContext,
    first: Word,
    second: Word,
    depth: usize,
    nodes: &mut usize,
) -> Result<u64, ObjectError> {
    let first = hash_at(ctx, first, depth + 1, nodes)?;
    Ok(mix(first, hash_at(ctx, second, depth + 1, nodes)?))
}

/// Mixes character words, so that a string and a character vector agree.
fn string_hash(ctx: &ThreadContext, string: Word) -> Result<u64, ObjectError> {
    (0..string_length(ctx, string)?).try_fold(SEED, |hash, index| {
        let character = u32::from(string_ref(ctx, string, index)?);
        Ok(mix(hash, Word::character(character).bits()))
    })
}

/// `EQUAL` compares the active elements of strings and bit vectors; every other
/// array is compared by identity.
fn vector_hash(ctx: &ThreadContext, word: Word) -> Result<u64, ObjectError> {
    let &[size] = array_dimensions(ctx, word)?.as_slice() else {
        return Ok(IDENTITY);
    };
    if !matches!(
        array_element_type(ctx, word)?,
        ArrayElementType::Character
            | ArrayElementType::BaseChar
            | ArrayElementType::Bit
            | ArrayElementType::Nil
    ) {
        return Ok(IDENTITY);
    }
    let length = if matches!(classify_object(ctx, word), ObjectRef::Array(_))
        && array_has_fill_pointer_p(ctx, word)?
    {
        fill_pointer(ctx, word)?
    } else {
        size
    };
    let mut hash = SEED;
    for index in 0..length {
        hash = mix(hash, array_row_major_ref(ctx, word, index)?.bits());
    }
    Ok(hash)
}
