use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, make_cons, rplacd};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::readtable::{SyntaxKind, readtable_from_word, syntax_kind};
use crate::token::intern_common_lisp;

use super::{ReadOptions, ReaderLabels, read_form, skip_whitespace};

/// Read a `'x`, `` `x ``, `,x`, or `,@x` form, expanding to a cons.
pub(super) fn read_quoted(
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

pub fn read_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Word, ReadError> {
    let head = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
    let tail = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
    read_list_inner(ctx, runtime, source, opts, rt, labels, &head, &tail)
}

/// Parse list elements into the caller-rooted head and tail slots.
fn read_list_inner(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    head: &ncl_object::HeapRootedWord,
    tail: &ncl_object::HeapRootedWord,
) -> Result<Word, ReadError> {
    loop {
        skip_whitespace(ctx, source, opts, rt)?;
        let Some(c) = source.peek_char() else {
            return Err(ReadError::UnexpectedEof);
        };
        if c == ')' {
            source.read_char();
            break;
        }
        if c == '.' {
            source.read_char();
            let follower = source.peek_char();
            if ends_token(ctx, rt, follower)? {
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
        let form = read_form(ctx, runtime, source, opts, rt, labels)?;
        let Some(form) = form else { continue };
        let cell = make_cons(ctx, runtime, form, Word::NIL)?;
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
        .map(|kind| matches!(kind, SyntaxKind::Whitespace | SyntaxKind::TerminatingMacro))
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
        skip_whitespace(ctx, source, opts, rt)?;
        match source.peek_char() {
            None => return Err(ReadError::UnexpectedEof),
            Some(')') => {
                source.read_char();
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
