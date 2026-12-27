//! The recursive reader and its public entry points.

use std::cell::Cell;
use std::collections::HashMap;
use std::thread::LocalKey;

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
pub use list::{proper_list, read_list, read_list_until, read_quoted};
pub use options::{current_read_suppression, is_read_suppressed};

/// The `#n=` labels of one top-level read.
pub type ReaderLabels = HashMap<i64, Label>;

const MAX_READ_DEPTH: usize = 128;
const MAX_MACRO_DEPTH: usize = 64;
thread_local! {
    static READ_DEPTH: Cell<usize> = const { Cell::new(0) };
    static MACRO_DEPTH: Cell<usize> = const { Cell::new(0) };
}

struct ReadDepth(&'static LocalKey<Cell<usize>>);

impl ReadDepth {
    fn enter(key: &'static LocalKey<Cell<usize>>, limit: usize) -> Result<Self, ReadError> {
        key.with(|depth| {
            let current = depth.get();
            if current >= limit {
                return Err(ReadError::Object(ncl_object::ObjectError::Storage(
                    ncl_object::StorageCondition::CapacityExceeded,
                )));
            }
            depth.set(current + 1);
            Ok(Self(key))
        })
    }
}

impl Drop for ReadDepth {
    fn drop(&mut self) {
        self.0.with(|depth| depth.set(depth.get() - 1));
    }
}

/// What a `#n=` label stands for.
#[derive(Debug)]
pub enum Label {
    /// Its form is still being read; the word is the placeholder a `#n#` inside
    /// the form was given, if there was one.
    Open(Option<HeapRootedWord>),
    /// The form read.
    Read(HeapRootedWord),
}

/// A form, and whether a token was the last thing read for it: `READ` consumes
/// the whitespace that ended such a token.
#[derive(Clone, Copy, Debug)]
pub struct Datum {
    pub word: Word,
    pub ends_in_token: bool,
}

impl Datum {
    /// A form that a delimiter of its own ended.
    pub const fn delimited(word: Word) -> Self {
        Self {
            word,
            ends_in_token: false,
        }
    }
}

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
    read_rooted(ctx, runtime, source, opts).map(|form| form.map(|(form, _)| form.get()))
}

/// Like [`read`], and tell whether the form ended in a token. The form is rooted,
/// so the caller can go on reading from `source`.
pub fn read_rooted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
) -> Result<Option<(HeapRootedWord, bool)>, ReadError> {
    if opts.read_base().is_dynamic() {
        opts.cache_read_base(opts.read_base().value());
    }
    let slot = HeapRootedWord::new(ctx, opts.readtable().object().as_word())?;
    let mut labels = ReaderLabels::new();
    if let Some(datum) = read_nested_datum(ctx, runtime, source, opts, &slot, &mut labels)? {
        slot.set(datum.word);
        return Ok(Some((slot, datum.ends_in_token)));
    }
    if source.peek_char(ctx, runtime)? == Some(')') {
        return Err(ReadError::UnmatchedRightParen);
    }
    Ok(None)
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
    read_nested_datum(ctx, runtime, source, opts, rt, labels)
        .map(|datum| datum.map(|datum| datum.word))
}

/// Like [`read_form`], and tell whether the form ended in a token.
pub fn read_nested_datum(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Option<Datum>, ReadError> {
    let mut after_formless_macro = false;
    loop {
        skip_whitespace(ctx, runtime, source, opts, rt)?;
        let Some(c) = source.peek_char(ctx, runtime)? else {
            return Ok(None);
        };
        // A form-less macro such as `#|...|#` leaves a closing paren to the caller,
        // even when whitespace or `;` comments sit between the two.
        if after_formless_macro && c == ')' {
            return Ok(None);
        }
        if let Some(datum) = read_step(ctx, runtime, source, opts, rt, labels, c)? {
            return Ok(Some(datum));
        }
        after_formless_macro = true;
    }
}

/// Read what starts at the peeked character `c`, or `None` when a macro
/// character produced nothing.
fn read_step(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    c: char,
) -> Result<Option<Datum>, ReadError> {
    let _depth = ReadDepth::enter(&READ_DEPTH, MAX_READ_DEPTH)?;
    ctx.check_control_stack()?;
    let kind = syntax_kind(ctx, readtable_from_word(rt.get())?, c)?;
    match kind {
        SyntaxKind::Constituent | SyntaxKind::SingleEscape | SyntaxKind::MultipleEscape => {
            let word = read_token(ctx, runtime, source, opts, rt)?;
            Ok(word.map(|word| Datum {
                word,
                ends_in_token: true,
            }))
        }
        SyntaxKind::TerminatingMacro
        | SyntaxKind::NonTerminatingMacro
        | SyntaxKind::CustomMacro(_) => {
            source.read_char(ctx, runtime)?;
            read_macro_char(ctx, runtime, source, opts, rt, labels, c)?
                .map(|datum| apply_suppress(ctx, runtime, datum, opts))
                .transpose()
        }
        SyntaxKind::Invalid => Err(ReadError::UninvocableMacroFunction(c)),
        SyntaxKind::Whitespace => Ok(None),
    }
}

fn apply_suppress(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Datum,
    opts: &ReadOptions,
) -> Result<Datum, ReadError> {
    let word = HeapRootedWord::new(ctx, datum.word)?;
    let suppressed = is_read_suppressed(ctx, runtime, opts)?;
    Ok(Datum {
        word: if suppressed { Word::NIL } else { word.get() },
        ends_in_token: datum.ends_in_token,
    })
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
) -> Result<Option<Datum>, ReadError> {
    match macro_entry(ctx, readtable_from_word(rt.get())?, c)? {
        MacroEntry::Standard(origin) => {
            read_standard_macro(ctx, runtime, source, opts, rt, labels, origin, c)
        }
        MacroEntry::Function(function) => {
            let _depth = ReadDepth::enter(&MACRO_DEPTH, MAX_MACRO_DEPTH)?;
            call_macro_function(
                ctx,
                runtime,
                source,
                function,
                &[Word::character(u32::from(c))],
            )
            .map(|form| form.map(Datum::delimited))
        }
        MacroEntry::Dispatch(table) => {
            let _depth = ReadDepth::enter(&MACRO_DEPTH, MAX_MACRO_DEPTH)?;
            crate::dispatch::read_user_dispatch(ctx, runtime, source, table)
                .map(|form| form.map(Datum::delimited))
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
) -> Result<Option<Datum>, ReadError> {
    let form = match origin {
        '(' => read_list(ctx, runtime, source, opts, rt, labels)?,
        ')' => return Err(ReadError::UnmatchedRightParen),
        '\'' => read_quoted(ctx, runtime, source, opts, rt, labels, "QUOTE")?,
        '`' => {
            let count = opts.open_backquotes().map(|count| count.saturating_add(1));
            read_with_backquotes(ctx, runtime, source, opts, rt, labels, "QUASIQUOTE", count)?
        }
        ',' => {
            let count = opts.open_backquotes();
            if count == Some(0) && !is_read_suppressed(ctx, runtime, opts)? {
                return Err(ReadError::CommaOutsideBackquote);
            }
            let count = count.map(|count| count.saturating_sub(1));
            let name = if matches!(source.peek_char(ctx, runtime)?, Some('@' | '.')) {
                source.read_char(ctx, runtime)?;
                "UNQUOTE-SPLICING"
            } else {
                "UNQUOTE"
            };
            read_with_backquotes(ctx, runtime, source, opts, rt, labels, name, count)?
        }
        '"' => read_string(ctx, runtime, source, rt, c)?,
        ';' => return skip_line(ctx, runtime, source).map(|()| None),
        '#' => return crate::dispatch::read_sharp(ctx, runtime, source, opts, rt, labels),
        // check-added-lines: allow(wildcard) any other character is no standard macro
        _ => return Err(ReadError::UninvocableMacroFunction(c)),
    };
    Ok(Some(Datum::delimited(form)))
}

/// Read a backquote or comma form whose operand has `count` backquotes around it.
fn read_with_backquotes(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
    name: &str,
    count: Option<u32>,
) -> Result<Word, ReadError> {
    let outer = opts.open_backquotes();
    opts.set_open_backquotes(count);
    let form = read_quoted(ctx, runtime, source, opts, rt, labels, name);
    opts.set_open_backquotes(outer);
    form
}

/// Read a string literal closed by `terminator`. Any character with
/// single-escape syntax quotes the one after it (CLHS 2.4.5).
fn read_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    rt: &HeapRootedWord,
    terminator: char,
) -> Result<Word, ReadError> {
    let mut chars: Vec<char> = Vec::new();
    loop {
        let ch = source
            .read_char(ctx, runtime)?
            .ok_or(ReadError::UnexpectedEof)?;
        if ch == terminator {
            break;
        }
        if syntax_kind(ctx, readtable_from_word(rt.get())?, ch)? == SyntaxKind::SingleEscape {
            let escaped = source.read_char(ctx, runtime)?;
            chars.push(escaped.ok_or(ReadError::UnexpectedEof)?);
        } else {
            chars.push(ch);
        }
    }
    Ok(make_string(ctx, runtime, &chars)?)
}
