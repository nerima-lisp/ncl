//! Macro character and dispatch macro character entries of a readtable.

use ncl_object::{
    HeapRootedWord, ObjectRef, Runtime, ThreadContext, Word, car, classify_object, make_cons,
    make_simple_vector, simple_vector_ref, simple_vector_set,
};

use crate::error::ReadError;
use crate::readtable::{
    CustomMacroKind, Readtable, SYNTAX_CONSTITUENT, TABLE_SIZE, standard_origin, table_index,
};

/// What a character's syntax entry does when the reader reaches it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MacroEntry {
    /// The behaviour of this standard macro character.
    Standard(char),
    /// A user function.
    Function(Word),
    /// A user dispatch macro character with its own sub-character table.
    Dispatch(Word),
    /// Not a macro character.
    None,
}

pub fn macro_entry(
    ctx: &ThreadContext,
    readtable: Readtable,
    ch: char,
) -> Result<MacroEntry, ReadError> {
    let Some(index) = table_index(ch) else {
        return Ok(MacroEntry::None);
    };
    let entry = simple_vector_ref(ctx, readtable.syntax_table(ctx)?, index)?;
    if let Some(origin) = entry.as_fixnum().and_then(standard_origin) {
        return Ok(MacroEntry::Standard(origin));
    }
    if !entry.is_cons() {
        return Ok(MacroEntry::None);
    }
    let function = car(ctx, entry)?;
    if matches!(classify_object(ctx, function), ObjectRef::SimpleVector(_)) {
        Ok(MacroEntry::Dispatch(function))
    } else {
        Ok(MacroEntry::Function(function))
    }
}

/// Return the reader macro function for `ch`, if a user one is installed.
///
/// # Errors
/// Returns an object-layer failure when the table is malformed.
pub fn get_macro_character(
    ctx: &mut ThreadContext,
    readtable: Readtable,
    ch: char,
) -> Result<Option<Word>, ReadError> {
    Ok(match macro_entry(ctx, readtable, ch)? {
        MacroEntry::Function(function) => Some(function),
        MacroEntry::Standard(_) | MacroEntry::Dispatch(_) | MacroEntry::None => None,
    })
}

const fn termination_flag(termination: CustomMacroKind) -> Word {
    match termination {
        CustomMacroKind::NonTerminating => Word::fixnum(1),
        CustomMacroKind::Terminating => Word::NIL,
    }
}

fn set_entry(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    readtable: &HeapRootedWord,
    index: usize,
    function: Word,
    flag: Word,
) -> Result<(), ReadError> {
    let entry = make_cons(ctx, runtime, function, flag)?;
    let table = Readtable::from_word(readtable.get()).syntax_table(ctx)?;
    simple_vector_set(ctx, table, index, entry)?;
    Ok(())
}

/// Install a reader macro function for `ch`. A `None` function removes the
/// macro status and makes `ch` a constituent.
///
/// # Errors
/// Returns an object-layer failure when the table is malformed.
pub fn set_macro_character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    readtable: Readtable,
    ch: char,
    function: Option<Word>,
    termination: CustomMacroKind,
) -> Result<(), ReadError> {
    let Some(index) = table_index(ch) else {
        return Ok(());
    };
    let Some(function) = function else {
        let table = readtable.syntax_table(ctx)?;
        simple_vector_set(ctx, table, index, Word::fixnum(SYNTAX_CONSTITUENT))?;
        return Ok(());
    };
    let readtable = HeapRootedWord::new(ctx, readtable.object().as_word())?;
    let function = HeapRootedWord::new(ctx, function)?;
    set_entry(
        ctx,
        runtime,
        &readtable,
        index,
        function.get(),
        termination_flag(termination),
    )
}

/// The sub-character table of the dispatch macro character `ch`.
fn sub_table(ctx: &ThreadContext, readtable: Readtable, ch: char) -> Result<Word, ReadError> {
    match macro_entry(ctx, readtable, ch)? {
        MacroEntry::Standard('#') => readtable.dispatch_table(ctx),
        MacroEntry::Dispatch(table) => Ok(table),
        MacroEntry::Standard(_) | MacroEntry::Function(_) | MacroEntry::None => {
            Err(ReadError::NotDispatchMacro(ch))
        }
    }
}

/// The function installed in `table` for `sub`, ignoring case.
pub fn sub_function(
    ctx: &ThreadContext,
    table: Word,
    sub: char,
) -> Result<Option<Word>, ReadError> {
    let Some(index) = table_index(sub.to_ascii_uppercase()) else {
        return Ok(None);
    };
    let entry = simple_vector_ref(ctx, table, index)?;
    if entry.is_cons() {
        Ok(Some(car(ctx, entry)?))
    } else {
        Ok(None)
    }
}

/// Return the dispatch reader macro function for `ch` sub-char `sub`, if any.
///
/// # Errors
/// Returns [`ReadError::NotDispatchMacro`] when `ch` does not dispatch.
pub fn get_dispatch_macro_character(
    ctx: &mut ThreadContext,
    readtable: Readtable,
    ch: char,
    sub: char,
) -> Result<Option<Word>, ReadError> {
    let table = sub_table(ctx, readtable, ch)?;
    sub_function(ctx, table, sub)
}

/// Install a dispatch reader macro function for `ch` sub-char `sub`. A `NIL`
/// function removes it.
///
/// # Errors
/// Returns [`ReadError::NotDispatchMacro`] when `ch` does not dispatch and
/// [`ReadError::InvalidDigit`] when `sub` is a decimal digit.
pub fn set_dispatch_macro_character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    readtable: Readtable,
    ch: char,
    sub: char,
    function: Word,
) -> Result<(), ReadError> {
    if sub.is_ascii_digit() {
        return Err(ReadError::InvalidDigit(sub));
    }
    let table = sub_table(ctx, readtable, ch)?;
    let Some(index) = table_index(sub.to_ascii_uppercase()) else {
        return Ok(());
    };
    if function == Word::NIL {
        simple_vector_set(ctx, table, index, Word::NIL)?;
        return Ok(());
    }
    let table = HeapRootedWord::new(ctx, table)?;
    let function = HeapRootedWord::new(ctx, function)?;
    let entry = make_cons(ctx, runtime, function.get(), Word::NIL)?;
    simple_vector_set(ctx, table.get(), index, entry)?;
    Ok(())
}

/// Make `ch` a dispatch macro character with no sub-characters. A character
/// that already dispatches as `#` does is left unchanged.
///
/// # Errors
/// Returns an object-layer failure when allocation fails.
pub fn make_dispatch_macro_character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    readtable: Readtable,
    ch: char,
    termination: CustomMacroKind,
) -> Result<(), ReadError> {
    let Some(index) = table_index(ch) else {
        return Ok(());
    };
    if macro_entry(ctx, readtable, ch)? == MacroEntry::Standard('#') {
        return Ok(());
    }
    let readtable = HeapRootedWord::new(ctx, readtable.object().as_word())?;
    let table = make_simple_vector(ctx, runtime, &[Word::NIL; TABLE_SIZE])?;
    let table = HeapRootedWord::new(ctx, table)?;
    set_entry(
        ctx,
        runtime,
        &readtable,
        index,
        table.get(),
        termination_flag(termination),
    )
}

/// Copy the syntax of `from` in `from_table` onto `to` in `to_table`.
///
/// # Errors
/// Returns an object-layer failure when a table is malformed.
pub fn set_syntax_from_char(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    to: char,
    from: char,
    to_table: Readtable,
    from_table: Readtable,
) -> Result<(), ReadError> {
    let Some(to_index) = table_index(to) else {
        return Ok(());
    };
    let to_table = HeapRootedWord::new(ctx, to_table.object().as_word())?;
    let entry = if let Some(from_index) = table_index(from) {
        simple_vector_ref(ctx, from_table.syntax_table(ctx)?, from_index)?
    } else {
        Word::fixnum(SYNTAX_CONSTITUENT)
    };
    let entry = crate::copy_readtable::copy_entry(ctx, runtime, entry)?;
    let table = Readtable::from_word(to_table.get()).syntax_table(ctx)?;
    simple_vector_set(ctx, table, to_index, entry)?;
    Ok(())
}
