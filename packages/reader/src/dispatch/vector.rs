//! `#(` and `#*` vector literals.

use ncl_arrays::{array_row_major_set, make_filled_vector};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word,
    make_simple_vector, make_specialized_array, with_rooted_slice,
};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{ReadOptions, ReaderLabels, is_read_suppressed, proper_list, read_list};
use crate::token::{Token, read_token_chars};

pub(super) fn sized_length(number: i64) -> Result<usize, ReadError> {
    usize::try_from(number).map_err(|_| ReadError::NumberOutOfRange)
}

/// The requested `#n` length, when it asks for more than the `supplied`
/// elements, which then repeat the last one (CLHS 2.4.8.3).
const fn extended_length(
    supplied: usize,
    length: Option<usize>,
) -> Result<Option<usize>, ReadError> {
    match length {
        Some(length) if length < supplied || (supplied == 0 && length > 0) => {
            Err(ReadError::ArraySyntax)
        }
        Some(length) if length > supplied => Ok(Some(length)),
        Some(_) | None => Ok(None),
    }
}

/// A vector of `length` elements: `elements`, then the last of them repeated.
///
/// The vector is allocated in the heap at its full length, so no Rust buffer is
/// sized from the `#n` prefix.
fn make_extended_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    elements: &[Word],
    length: usize,
) -> Result<Word, ReadError> {
    with_rooted_slice(ctx, elements, |ctx, elements| {
        let last = elements.last().copied().ok_or(ObjectError::Layout)?;
        let vector = make_filled_vector(ctx, runtime, element_type, length, last)?;
        for (index, element) in elements.iter().enumerate() {
            array_row_major_set(ctx, vector, index, *element)?;
        }
        Ok(vector)
    })
    .map_err(ReadError::from)
}

/// Read a `#(` or `#n(` vector literal.
pub(super) fn read_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    length: Option<usize>,
) -> Result<Word, ReadError> {
    let list = read_list(ctx, runtime, source, opts, rt, labels)?;
    let list = HeapRootedWord::new(ctx, list)?;
    if is_read_suppressed(ctx, runtime, opts)? {
        return Ok(Word::NIL);
    }
    let elements = proper_list(ctx, list.get())?.ok_or(ReadError::ArraySyntax)?;
    match extended_length(elements.len(), length)? {
        Some(length) => make_extended_vector(ctx, runtime, ArrayElementType::T, &elements, length),
        None => Ok(make_simple_vector(ctx, runtime, &elements)?),
    }
}

/// Read a `#*` or `#n*` bit vector literal.
pub(super) fn read_bit_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    length: Option<usize>,
) -> Result<Word, ReadError> {
    let token = read_token_chars(ctx, runtime, source, rt)?;
    if is_read_suppressed(ctx, runtime, opts)? {
        return Ok(Word::NIL);
    }
    let bits = token
        .iter()
        .flat_map(Token::characters)
        .map(|c| {
            (!c.is_escaped())
                .then(|| c.character().to_digit(2))
                .flatten()
                .map(|bit| Word::fixnum(i64::from(bit)))
                .ok_or(ReadError::ArraySyntax)
        })
        .collect::<Result<Vec<_>, _>>()?;
    match extended_length(bits.len(), length)? {
        Some(length) => make_extended_vector(ctx, runtime, ArrayElementType::Bit, &bits, length),
        None => Ok(make_specialized_array(
            ctx,
            runtime,
            ArrayElementType::Bit,
            &bits,
        )?),
    }
}
