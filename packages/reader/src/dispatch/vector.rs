//! `#(` and `#*` vector literals.

use ncl_object::{
    ArrayElementType, HeapRootedWord, HeapRootedWords, Runtime, ThreadContext, Word, car, cdr,
    make_simple_vector, make_specialized_array,
};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{ReadOptions, ReaderLabels, is_read_suppressed, read_list};
use crate::token::{Token, read_token_chars};

pub(super) fn sized_length(number: i64) -> Result<usize, ReadError> {
    usize::try_from(number).map_err(|_| ReadError::NumberOutOfRange)
}

/// Extend `elements` to the `#n` length by repeating the last one (CLHS 2.4.8.3).
fn fill_to_length<T: Clone>(elements: &mut Vec<T>, length: Option<usize>) -> Result<(), ReadError> {
    let Some(length) = length else {
        return Ok(());
    };
    if length < elements.len() {
        return Err(ReadError::ArraySyntax);
    }
    if length == elements.len() {
        return Ok(());
    }
    let last = elements.last().cloned().ok_or(ReadError::ArraySyntax)?;
    elements
        .try_reserve_exact(length - elements.len())
        .map_err(|_| ReadError::NumberOutOfRange)?;
    elements.resize(length, last);
    Ok(())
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
    if is_read_suppressed(ctx, runtime, opts)? {
        return Ok(Word::NIL);
    }
    let cursor = HeapRootedWord::new(ctx, list)?;
    let mut elements = HeapRootedWords::default();
    while cursor.get() != Word::NIL {
        if !cursor.get().is_cons() {
            return Err(ReadError::ArraySyntax);
        }
        let element = car(ctx, cursor.get())?;
        elements.push(ctx, element)?;
        cursor.set(cdr(ctx, cursor.get())?);
    }
    let mut elements = elements.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    fill_to_length(&mut elements, length)?;
    Ok(make_simple_vector(ctx, runtime, &elements)?)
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
    let mut bits = token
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
    fill_to_length(&mut bits, length)?;
    Ok(make_specialized_array(
        ctx,
        runtime,
        ArrayElementType::Bit,
        &bits,
    )?)
}
