//! Keyword and bounding-index arguments shared by the reader builtins.

use ncl_object::{
    HeapRootedWord, LispError, ObjectError, ObjectRef, ProgramError, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, string_length, string_ref, symbol_name,
    symbol_package,
};

use crate::builtin_support::{
    pending_integer_range_type_error, pending_type_error, signal_reader_error,
};

/// The values of `names` in a keyword argument tail; the leftmost occurrence
/// wins (CLHS 3.4.1.4). The words are not rooted: consume them before the next
/// allocation.
pub fn keyword_values<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    if !arguments.len().is_multiple_of(2) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
        return Err(ObjectError::TypeError);
    }
    let mut found = [None; N];
    let mut allow_other_keys = None;
    let mut unknown_keyword = false;
    // check-added-lines: allow(index) Array destructuring does not index a slice.
    for [key, value] in arguments.as_chunks::<2>().0 {
        let value = value.get();
        let name = keyword_name(ctx, runtime, key.get())?;
        if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
            continue;
        }
        let slot = name
            .and_then(|name| names.iter().position(|candidate| *candidate == name))
            .and_then(|position| found.get_mut(position));
        match slot {
            Some(slot) => {
                slot.get_or_insert(value);
            }
            None => unknown_keyword = true,
        }
    }
    if unknown_keyword && allow_other_keys != Some(true) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    Ok(found)
}

/// The `:START` and `:END` bounding indices of a string of `length` characters.
pub fn bounded_range(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    start: Option<Word>,
    end: Option<Word>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let start = match start {
        Some(value) => bounded_index(ctx, runtime, value, length)?,
        None => 0,
    };
    let end = match end {
        Some(value) if value != Word::NIL => bounded_index(ctx, runtime, value, length)?,
        Some(_) | None => length,
    };
    if start > end {
        pending_index_type_error(
            ctx,
            runtime,
            Word::fixnum(i64::try_from(start).map_err(|_| ObjectError::Layout)?),
            length,
        )?;
        return Err(ObjectError::TypeError);
    }
    Ok((start, end))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ObjectRef is non-exhaustive and all nonintegers are rejected"
)]
fn bounded_index(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
    length: usize,
) -> Result<usize, ObjectError> {
    let index = match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => usize::try_from(value).ok(),
        ObjectRef::Bignum(value) => {
            let bignum = ncl_object::Bignum::from_word(value);
            if bignum_sign(ctx, bignum)? {
                return invalid_index(ctx, runtime, word, length);
            }
            let mut result = 0_u128;
            for limb in bignum_limbs(ctx, bignum)?.iter().rev() {
                let Some(next) = result
                    .checked_mul(1_u128 << 32)
                    .and_then(|value| value.checked_add(u128::from(*limb)))
                else {
                    return invalid_index(ctx, runtime, word, length);
                };
                result = next;
            }
            usize::try_from(result).ok()
        }
        // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive; nonintegers are type errors.
        _ => {
            pending_type_error(ctx, runtime, word, "INTEGER")?;
            return Err(ObjectError::TypeError);
        }
    };
    match index {
        Some(index) if index <= length => Ok(index),
        Some(_) | None => invalid_index(ctx, runtime, word, length),
    }
}

fn invalid_index(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
    length: usize,
) -> Result<usize, ObjectError> {
    pending_index_type_error(ctx, runtime, word, length)?;
    Err(ObjectError::TypeError)
}

fn pending_index_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    length: usize,
) -> Result<(), ObjectError> {
    let length = i64::try_from(length).map_err(|_| ObjectError::Layout)?;
    pending_integer_range_type_error(ctx, runtime, datum, Word::fixnum(0), Word::fixnum(length))
        .or_else(|error| signal_reader_error(ctx, &error, Word::NIL).map(|_| ()))
}

fn keyword_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    let keyword = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::PackageConflict)?;
    if symbol_package(ctx, word)? != keyword {
        return Ok(None);
    }
    let name = symbol_name(ctx, word)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}
