use super::{cons_argument, list_word, object_car, object_cdr};
use crate::domain::result_type::named_type_error;
use ncl_object::{Fixnum, LispError, List, Runtime, ThreadContext, Word};
use std::collections::HashSet;

fn nonnegative_index(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    index: Fixnum,
) -> Result<i64, LispError> {
    if index.value() < 0 {
        return Err(named_type_error(
            ctx,
            runtime,
            index.as_word(),
            "UNSIGNED-BYTE",
        )?);
    }
    Ok(index.value())
}

/// Take the CDR `index` times. The list may be dotted or circular.
fn tail(ctx: &ThreadContext, index: i64, mut cursor: Word) -> Result<Word, LispError> {
    for _ in 0..index {
        if cursor == Word::NIL {
            return Ok(Word::NIL);
        }
        cursor = object_cdr(ctx, cons_argument(cursor)?)?;
    }
    Ok(cursor)
}

fn nth_word(ctx: &ThreadContext, index: i64, list: Word) -> Result<Word, LispError> {
    let tail = tail(ctx, index, list)?;
    if tail == Word::NIL {
        Ok(Word::NIL)
    } else {
        Ok(object_car(ctx, cons_argument(tail)?)?)
    }
}

pub fn nth(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    index: Fixnum,
    value: List,
) -> Result<Word, LispError> {
    let list = list_word(value);
    let index = nonnegative_index(ctx, runtime, index)?;
    nth_word(ctx, index, list)
}

pub fn nthcdr(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    index: Fixnum,
    value: List,
) -> Result<Word, LispError> {
    let list = list_word(value);
    let index = nonnegative_index(ctx, runtime, index)?;
    tail(ctx, index, list)
}

pub fn list_length(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: List,
) -> Result<Word, LispError> {
    let mut cursor = list_word(value);
    let mut visited = HashSet::new();
    while cursor != Word::NIL {
        if !visited.insert(cursor) {
            return Ok(Word::NIL);
        }
        cursor = object_cdr(ctx, cursor)?;
    }
    drop(visited);
    super::length(ctx, runtime, super::Sequence::List(value))
}

macro_rules! list_nth { ($($name:ident => $index:literal),+ $(,)?) => { $(pub fn $name(ctx: &mut ThreadContext, _: &Runtime, value: List) -> Result<Word, LispError> { nth_word(ctx, $index, list_word(value)) })+ }; }
list_nth!(first => 0, second => 1, third => 2, fourth => 3, fifth => 4, sixth => 5, seventh => 6, eighth => 7, ninth => 8, tenth => 9);
