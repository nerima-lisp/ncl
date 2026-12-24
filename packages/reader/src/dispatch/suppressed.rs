//! Dispatch macros while `*read-suppress*` is true.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext};

use crate::error::ReadError;
use crate::input::CharSource;
use crate::reader::{ReadOptions, ReaderLabels, read_form, read_list};
use crate::token::read_token_chars;

/// Consume what follows the dispatch character `sub` without building its
/// value, whatever the numeric argument was (CLHS 2.4.8): a form, a list, or a
/// token, according to what the macro reads.
pub(super) fn skip_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &HeapRootedWord,
    labels: &mut ReaderLabels,
    sub: char,
) -> Result<(), ReadError> {
    match sub.to_ascii_lowercase() {
        '\'' | '.' | '=' | 'a' | 'c' | 'p' | 's' => {
            read_form(ctx, runtime, source, opts, rt, labels)?.ok_or(ReadError::UnexpectedEof)?;
        }
        '(' => {
            read_list(ctx, runtime, source, opts, rt, labels)?;
        }
        '*' | ':' | 'b' | 'd' | 'o' | 'r' | 'x' => {
            read_token_chars(ctx, runtime, source, rt)?;
        }
        '\\' => {
            source
                .read_char(ctx, runtime)?
                .ok_or(ReadError::UnexpectedEof)?;
            read_token_chars(ctx, runtime, source, rt)?;
        }
        '#' => {}
        // check-added-lines: allow(wildcard) any other character has no standard dispatch macro
        _ => return Err(ReadError::UndefinedDispatchMacro(sub)),
    }
    Ok(())
}
