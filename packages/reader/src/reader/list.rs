use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, car, cdr, make_cons, rplacd};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::readtable::{CustomMacroKind, SyntaxKind, readtable_from_word, syntax_kind};
use crate::token::intern_common_lisp;

use super::{ReadOptions, ReaderLabels, is_read_suppressed, read_form, read_step, skip_whitespace};

/// Read a `'x`, `` `x ``, `,x`, `,@x`, or `#'x` form, expanding to a cons.
pub fn read_quoted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
    name: &str,
) -> Result<Word, ReadError> {
    let form = read_form(ctx, runtime, source, opts, rt, labels)?;
    let Some(form) = form else {
        return Err(ReadError::UnexpectedEof);
    };
    let form = HeapRootedWord::new(ctx, form)?;
    let symbol = intern_common_lisp(ctx, runtime, name)?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    let cell = make_cons(ctx, runtime, form.get(), Word::NIL)?;
    let cell = HeapRootedWord::new(ctx, cell)?;
    Ok(make_cons(ctx, runtime, symbol.get(), cell.get())?)
}

/// The elements of `list`, or `None` when it is dotted or circular.
///
/// The words are unrooted: they are valid until the next allocation. The
/// checkpoint moves ahead at doubling distances, so a circular list meets it
/// within a bounded number of turns.
pub fn proper_list(ctx: &ThreadContext, list: Word) -> Result<Option<Vec<Word>>, ReadError> {
    let mut elements = Vec::new();
    let mut cursor = list;
    let mut checkpoint = list;
    let mut distance = 1_usize;
    while cursor != Word::NIL {
        if !cursor.is_cons() {
            return Ok(None);
        }
        elements.push(car(ctx, cursor)?);
        cursor = cdr(ctx, cursor)?;
        if cursor == checkpoint {
            return Ok(None);
        }
        if elements.len() == distance {
            checkpoint = cursor;
            distance = distance.saturating_mul(2);
        }
    }
    Ok(Some(elements))
}

pub fn read_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Word, ReadError> {
    read_list_until(ctx, runtime, source, opts, rt, labels, ')')
}

/// Read list elements through the closing character `closer`.
pub fn read_list_until(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    closer: char,
) -> Result<Word, ReadError> {
    let head = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
    let tail = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
    loop {
        skip_whitespace(ctx, runtime, source, opts, rt)?;
        let Some(c) = source.peek_char(ctx, runtime)? else {
            return Err(ReadError::UnexpectedEof);
        };
        if c == closer {
            source.read_char(ctx, runtime)?;
            break;
        }
        if c == '.' {
            source.read_char(ctx, runtime)?;
            let follower = source.peek_char(ctx, runtime)?;
            if ends_token(ctx, rt, follower)? {
                if is_read_suppressed(ctx, runtime, opts)? {
                    continue;
                }
                if head.get() == Word::NIL {
                    return Err(ReadError::DotWithoutCdr);
                }
                let cdr = read_form(ctx, runtime, source, opts, rt, labels)?;
                let Some(cdr) = cdr else {
                    return Err(ReadError::DotWithoutCdr);
                };
                rplacd(ctx, tail.get(), cdr)?;
                close_after_cdr(ctx, runtime, source, opts, rt, labels)?;
                break;
            }
            source.unread_char('.');
        }
        let Some(datum) = read_step(ctx, runtime, source, opts, rt, labels, c)? else {
            continue;
        };
        let cell = make_cons(ctx, runtime, datum.word, Word::NIL)?;
        if head.get() == Word::NIL {
            head.set(cell);
        } else {
            rplacd(ctx, tail.get(), cell)?;
        }
        tail.set(cell);
    }
    Ok(head.get())
}

/// Whether a `.` followed by `follower` is a token of its own.
fn ends_token(
    ctx: &ThreadContext,
    rt: &HeapRootedWord,
    follower: Option<char>,
) -> Result<bool, ReadError> {
    let Some(follower) = follower else {
        return Ok(true);
    };
    readtable_from_word(rt.get())
        .and_then(|table| syntax_kind(ctx, table, follower))
        .map(|kind| {
            matches!(
                kind,
                SyntaxKind::Whitespace
                    | SyntaxKind::TerminatingMacro
                    | SyntaxKind::CustomMacro(CustomMacroKind::Terminating)
            )
        })
}

/// Consume the `)` after a dotted cdr, allowing form-less macros before it.
fn close_after_cdr(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<(), ReadError> {
    loop {
        skip_whitespace(ctx, runtime, source, opts, rt)?;
        match source.peek_char(ctx, runtime)? {
            None => return Err(ReadError::UnexpectedEof),
            Some(')') => {
                source.read_char(ctx, runtime)?;
                return Ok(());
            }
            Some(_) => {
                if read_form(ctx, runtime, source, opts, rt, labels)?.is_some() {
                    return Err(ReadError::UnmatchedRightParen);
                }
            }
        }
    }
}
