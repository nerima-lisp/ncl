//! Dispatch macro characters installed by the program.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::macro_call::call_macro_function;
use crate::macro_table::sub_function;
use crate::readtable::readtable_from_word;

/// The function the program installed for `#` followed by `sub`.
pub(super) fn user_sub_function(
    ctx: &ThreadContext,
    rt: &ncl_object::HeapRootedWord,
    sub: char,
) -> Result<Option<Word>, ReadError> {
    let table = readtable_from_word(rt.get())?.dispatch_table(ctx)?;
    sub_function(ctx, table, sub)
}

pub(super) fn call_sub_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    function: Word,
    sub: char,
    number: Word,
) -> Result<Option<Word>, ReadError> {
    let arguments = [Word::character(u32::from(sub)), number];
    call_macro_function(ctx, runtime, source, function, &arguments)
}

/// Run a user dispatch macro character whose sub-character table is `table`.
pub fn read_user_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    table: Word,
) -> Result<Option<Word>, ReadError> {
    let table = HeapRootedWord::new(ctx, table)?;
    let number = match source.peek_char(ctx, runtime)? {
        Some(c) if c.is_ascii_digit() => Word::fixnum(read_label_number(ctx, runtime, source)?),
        Some(_) | None => Word::NIL,
    };
    let Some(sub) = source.read_char(ctx, runtime)? else {
        return Err(ReadError::UnexpectedEof);
    };
    let function =
        sub_function(ctx, table.get(), sub)?.ok_or(ReadError::UndefinedDispatchMacro(sub))?;
    call_sub_function(ctx, runtime, source, function, sub, number)
}

/// Read an unsigned decimal label number.
pub(super) fn read_label_number(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
) -> Result<i64, ReadError> {
    let mut digits = String::new();
    while let Some(c) = source.peek_char(ctx, runtime)? {
        if c.is_ascii_digit() {
            digits.push(c);
            source.read_char(ctx, runtime)?;
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return Err(ReadError::InvalidNumber("missing label number".to_owned()));
    }
    digits
        .parse::<i64>()
        .map_err(|_| ReadError::NumberOutOfRange)
}
