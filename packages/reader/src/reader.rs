//! The recursive reader and its public entry points.

use std::collections::HashMap;

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, make_string};

use crate::error::ReadError;
use crate::input::{CharSource, StringSource};
use crate::macro_call::call_macro_function;
use crate::macro_table::{MacroEntry, macro_entry};
use crate::readtable::{SyntaxKind, readtable_from_word, syntax_kind};
use crate::token::read_token;

mod config;
mod list;
mod options;
pub use config::{
    FloatFormat, PackageName, ReadBase, ReadEvaluation, ReadOptions, ReadSuppression,
};
use list::read_quoted;
pub use list::{read_list, read_list_until};
pub use options::{current_read_suppression, is_read_suppressed};

pub type ReaderLabels = HashMap<i64, HeapRootedWord>;

/// Read the next form from `source` using the supplied reader options.
///
/// Returns `None` when the source has no more forms.
///
/// # Errors
/// Returns a reader error for malformed input or disabled or unavailable read-time evaluation.
pub fn read(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
) -> Result<Option<Word>, ReadError> {
    read_with_token_kind(ctx, runtime, source, opts).map(|(form, _)| form)
}

pub fn read_with_token_kind(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
) -> Result<(Option<Word>, bool), ReadError> {
    if opts.read_base().is_dynamic() {
        opts.cache_read_base(opts.read_base().value());
    }
    let rt = ncl_object::HeapRootedWord::new(ctx, opts.readtable().object().as_word())?;
    let mut labels = ReaderLabels::new();
    read_form_with_token_kind(ctx, runtime, source, opts, &rt, &mut labels).and_then(
        |(form, token)| {
            if form.is_none() && source.peek_char(ctx, runtime)? == Some(')') {
                Err(ReadError::UnmatchedRightParen)
            } else {
                Ok((form, token))
            }
        },
    )
}

/// Read the next form, preserving any trailing whitespace.
///
/// This entry point never consumes trailing whitespace, so the behavior is the same
/// as [`read`].
///
/// # Errors
/// Returns a [`ReadError`] describing the lexical or dispatch failure.
pub fn read_preserving_whitespace(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
) -> Result<Option<Word>, ReadError> {
    read(ctx, runtime, source, opts)
}

/// Read the next form from a string slice.
///
/// # Errors
/// Returns a [`ReadError`] describing the lexical or dispatch failure.
pub fn read_from_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    text: &str,
    opts: &ReadOptions,
) -> Result<Option<Word>, ReadError> {
    let mut source = StringSource::new(text);
    read(ctx, runtime, &mut source, opts)
}

/// Reads a list from `source` through its closing right parenthesis.
///
/// # Errors
/// Returns a reader error for malformed list syntax or end of input before the delimiter.
pub fn read_delimited_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
) -> Result<Word, ReadError> {
    let rt = ncl_object::HeapRootedWord::new(ctx, opts.readtable().object().as_word())?;
    let mut labels = ReaderLabels::new();
    read_list(ctx, runtime, source, opts, &rt, &mut labels)
}

/// Read one form, recursing past comments and suppressed forms.
///
/// `rt` is a rooted slot owned by the caller. Label values live in the
/// caller-owned rooted map, so collection cannot leave stale words in it.
pub fn read_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Option<Word>, ReadError> {
    read_form_with_token_kind(ctx, runtime, source, opts, rt, labels).map(|(form, _)| form)
}

fn read_form_with_token_kind(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<(Option<Word>, bool), ReadError> {
    let mut after_formless_macro = false;
    loop {
        skip_whitespace(ctx, runtime, source, opts, rt)?;
        let Some(c) = source.peek_char(ctx, runtime)? else {
            return Ok((None, false));
        };
        // A form-less macro such as `#|...|#` leaves a closing paren to the caller,
        // even when whitespace or `;` comments sit between the two.
        if after_formless_macro && c == ')' {
            return Ok((None, false));
        }
        if let Some(read) = read_step(ctx, runtime, source, opts, rt, labels, c)? {
            return Ok(read);
        }
        after_formless_macro = true;
    }
}

/// Read what starts at the peeked character `c`: a form and whether it was a
/// token, or `None` when a macro character produced nothing.
fn read_step(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    c: char,
) -> Result<Option<(Option<Word>, bool)>, ReadError> {
    let kind = syntax_kind(ctx, readtable_from_word(rt.get())?, c)?;
    let (form, token) = match kind {
        SyntaxKind::Constituent | SyntaxKind::SingleEscape | SyntaxKind::MultipleEscape => {
            (read_token(ctx, runtime, source, opts, rt)?, true)
        }
        SyntaxKind::TerminatingMacro
        | SyntaxKind::NonTerminatingMacro
        | SyntaxKind::CustomMacro(_) => {
            source.read_char(ctx, runtime)?;
            let form = read_macro_char(ctx, runtime, source, opts, rt, labels, c)?;
            if form.is_none() {
                return Ok(None);
            }
            (form, false)
        }
        SyntaxKind::Invalid => return Err(ReadError::UninvocableMacroFunction(c)),
        SyntaxKind::Whitespace => return Ok(None),
    };
    apply_suppress(ctx, runtime, form, opts).map(|form| Some((form, token)))
}

fn apply_suppress(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Option<Word>,
    opts: &ReadOptions,
) -> Result<Option<Word>, ReadError> {
    if is_read_suppressed(ctx, runtime, opts)? {
        Ok(Some(Word::NIL))
    } else {
        Ok(form)
    }
}

/// Skip whitespace and `;` line comments.
fn skip_whitespace(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    _opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
) -> Result<(), ReadError> {
    loop {
        let Some(c) = source.peek_char(ctx, runtime)? else {
            return Ok(());
        };
        let table = readtable_from_word(rt.get())?;
        if syntax_kind(ctx, table, c)? == SyntaxKind::Whitespace {
            source.read_char(ctx, runtime)?;
        } else if macro_entry(ctx, table, c)? == MacroEntry::Standard(';') {
            source.read_char(ctx, runtime)?;
            skip_line(ctx, runtime, source)?;
        } else {
            return Ok(());
        }
    }
}

fn skip_line(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
) -> Result<(), ReadError> {
    while let Some(ch) = source.read_char(ctx, runtime)? {
        if ch == '\n' {
            break;
        }
    }
    Ok(())
}

/// Run the macro character `c`, which has just been consumed.
fn read_macro_char(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    c: char,
) -> Result<Option<Word>, ReadError> {
    match macro_entry(ctx, readtable_from_word(rt.get())?, c)? {
        MacroEntry::Standard(origin) => {
            read_standard_macro(ctx, runtime, source, opts, rt, labels, origin, c)
        }
        MacroEntry::Function(function) => call_macro_function(
            ctx,
            runtime,
            source,
            function,
            &[Word::character(u32::from(c))],
        ),
        MacroEntry::Dispatch(table) => {
            crate::dispatch::read_user_dispatch(ctx, runtime, source, table)
        }
        MacroEntry::None => Err(ReadError::UninvocableMacroFunction(c)),
    }
}

/// The behaviour of the standard macro character `origin`, invoked as `c`.
pub fn read_standard_macro(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    origin: char,
    c: char,
) -> Result<Option<Word>, ReadError> {
    match origin {
        '(' => read_list(ctx, runtime, source, opts, rt, labels).map(Some),
        ')' => Err(ReadError::UnmatchedRightParen),
        '\'' => read_quoted(ctx, runtime, source, opts, rt, labels, "QUOTE").map(Some),
        '`' => read_quoted(ctx, runtime, source, opts, rt, labels, "QUASIQUOTE").map(Some),
        ',' => {
            if matches!(source.peek_char(ctx, runtime)?, Some('@' | '.')) {
                source.read_char(ctx, runtime)?;
                read_quoted(ctx, runtime, source, opts, rt, labels, "UNQUOTE-SPLICING").map(Some)
            } else {
                read_quoted(ctx, runtime, source, opts, rt, labels, "UNQUOTE").map(Some)
            }
        }
        '"' => read_string(ctx, runtime, source, c).map(Some),
        ';' => skip_line(ctx, runtime, source).map(|()| None),
        '#' => crate::dispatch::read_sharp(ctx, runtime, source, opts, rt, labels),
        _ => Err(ReadError::UninvocableMacroFunction(c)),
    }
}

/// Read a string literal closed by `terminator`.
fn read_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    terminator: char,
) -> Result<Word, ReadError> {
    let mut chars: Vec<char> = Vec::new();
    loop {
        match source.read_char(ctx, runtime)? {
            None => return Err(ReadError::UnexpectedEof),
            Some(ch) if ch == terminator => break,
            Some('\\') => {
                let Some(escaped) = source.read_char(ctx, runtime)? else {
                    return Err(ReadError::UnexpectedEof);
                };
                chars.push(escaped);
            }
            Some(ch) => chars.push(ch),
        }
    }
    Ok(make_string(ctx, runtime, &chars)?)
}
