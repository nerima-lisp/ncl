//! Logical blocks and the `PPRINT-*` operators.
//!
//! The outermost block of a target stream collects its body's output in a
//! string output stream and records the layout operators beside it. When that
//! block ends, [`layout::layout`] breaks the lines and writes the result to the
//! target. The block stack is per thread and holds a frame only while the
//! block's body runs.

mod layout;
mod operators;
mod text;

pub use layout::{Event, Limits, NewlineKind, TabKind};
pub use operators::{
    pprint, pprint_fill, pprint_indent, pprint_linear, pprint_newline, pprint_tab, pprint_tabular,
};
pub use text::{LayoutText, capture_output, records_layout, write_layout};

use std::cell::RefCell;

use ncl_object::{
    Bignum, BuiltinArgs, HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime,
    SizeLimit, ThreadContext, Word, bignum_sign, car, cdr, classify_object, make_string,
};

use self::layout::layout_within;
use crate::PrintOptions;
use crate::array::string_characters;
use crate::builtins::{call_builtin, emit, funcall, intern, output_stream, variable_value};
use crate::circle::CircleLabel;
use crate::circle::scope::{CircleScope, IndependentOutput, has_circle_label};
use crate::type_error::string_type_error;

/// The column the pretty printer breaks at when `*PRINT-RIGHT-MARGIN*` is nil.
const DEFAULT_MARGIN: usize = 80;

struct Frame {
    buffer: HeapRootedWord,
    /// The list `PPRINT-POP` has not consumed yet; absent on a frame that only
    /// collects output for [`capture_output`].
    list: Option<HeapRootedWord>,
    count: usize,
    /// The recorded layout operators; absent when `buffer` belongs to an outer
    /// frame or takes no layout.
    events: Option<Vec<(usize, Event)>>,
}

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// The number of logical blocks whose body is running on this thread.
pub fn depth() -> usize {
    FRAMES.with(|frames| {
        frames
            .borrow()
            .iter()
            .filter(|frame| frame.list.is_some())
            .count()
    })
}

/// Whether `stream` collects the output of a logical block on this thread.
pub fn collects_block(stream: Word) -> bool {
    FRAMES.with(|frames| {
        frames
            .borrow()
            .iter()
            .any(|frame| frame.buffer.get() == stream)
    })
}

fn is_recording(buffer: Word) -> bool {
    FRAMES.with(|frames| {
        frames
            .borrow()
            .iter()
            .any(|frame| frame.events.is_some() && frame.buffer.get() == buffer)
    })
}

fn record(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    buffer: Word,
    event: Event,
) -> Result<(), ObjectError> {
    if !is_recording(buffer) {
        return Ok(());
    }
    let position = call_builtin(ctx, runtime, "FILE-POSITION", &[buffer])?
        .as_fixnum()
        .and_then(|position| usize::try_from(position).ok())
        .ok_or(ObjectError::Layout)?;
    FRAMES.with(|frames| {
        if let Some(events) = frames
            .borrow_mut()
            .iter_mut()
            .rev()
            .filter(|frame| frame.buffer.get() == buffer)
            .find_map(|frame| frame.events.as_mut())
        {
            events.push((position, event));
        }
    });
    Ok(())
}

/// Write `text` to the Lisp stream `stream`.
fn write_text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: &HeapRootedWord,
    text: &str,
) -> Result<(), ObjectError> {
    if text.is_empty() {
        return Ok(());
    }
    let characters: Vec<char> = text.chars().collect();
    let string = make_string(ctx, runtime, &characters)?;
    call_builtin(ctx, runtime, "WRITE-STRING", &[string, stream.get()])?;
    Ok(())
}

struct Block {
    prefix: String,
    per_line: bool,
    suffix: String,
}

/// Run `body` inside a logical block that writes to `stream` and pops `list`.
///
/// `body` receives the stream it must write to. A `list` that is not a list is
/// written with the current printer variables and `body` does not run.
fn logical_block(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    list: Word,
    block: &Block,
    body: impl FnOnce(&mut ThreadContext, &HeapRootedWord) -> Result<(), ObjectError>,
) -> Result<(), ObjectError> {
    let list = HeapRootedWord::new(ctx, list)?;
    let stream = output_stream(ctx, runtime, Some(stream))?;
    let target = HeapRootedWord::new(ctx, stream)?;
    let _independent = IndependentOutput::enter(Some(target.get()));
    let options = PrintOptions::from_specials(ctx, runtime).effective();
    if list.get() != Word::NIL && !list.get().is_cons() {
        return emit(ctx, runtime, list.get(), target.get(), options);
    }
    if options.level().is_some_and(|level| depth() >= level.get()) {
        return write_text(ctx, runtime, &target, "#");
    }
    let (_scope, label) = CircleScope::enter(ctx, runtime, list.get(), &options)?;
    match label {
        Some(CircleLabel::Reference(label)) => {
            return write_text(ctx, runtime, &target, &format!("#{label}#"));
        }
        Some(CircleLabel::Definition(label)) => {
            write_text(ctx, runtime, &target, &format!("#{label}="))?;
        }
        None => {}
    }
    let owns_buffer = options.pretty() && !is_recording(target.get());
    let buffer = if owns_buffer {
        call_builtin(ctx, runtime, "MAKE-STRING-OUTPUT-STREAM", &[])?
    } else {
        target.get()
    };
    let buffer = HeapRootedWord::new(ctx, buffer)?;
    let frame = Frame {
        buffer: HeapRootedWord::new(ctx, buffer.get())?,
        list: Some(list),
        count: 0,
        events: owns_buffer.then(Vec::new),
    };
    FRAMES.with(|frames| frames.borrow_mut().push(frame));
    let result = run_body(ctx, runtime, &buffer, block, body);
    let frame = FRAMES.with(|frames| frames.borrow_mut().pop());
    result?;
    let Some(events) = frame.and_then(|frame| frame.events) else {
        return Ok(());
    };
    let string = call_builtin(ctx, runtime, "GET-OUTPUT-STREAM-STRING", &[buffer.get()])?;
    let text = string_characters(ctx, string)?;
    let limits = layout_limits(ctx, runtime);
    let column = column_of(ctx, runtime, target.get())?;
    let room = SizeLimit::of(runtime);
    let laid_out = layout_within(&text, &events, limits, column, room)?;
    write_text(ctx, runtime, &target, &laid_out)
}

fn run_body(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    buffer: &HeapRootedWord,
    block: &Block,
    body: impl FnOnce(&mut ThreadContext, &HeapRootedWord) -> Result<(), ObjectError>,
) -> Result<(), ObjectError> {
    record(
        ctx,
        runtime,
        buffer.get(),
        Event::Open {
            prefix: block.prefix.chars().count(),
            per_line: block.per_line.then(|| block.prefix.clone()),
        },
    )?;
    write_text(ctx, runtime, buffer, &block.prefix)?;
    body(ctx, buffer)?;
    write_text(ctx, runtime, buffer, &block.suffix)?;
    record(ctx, runtime, buffer.get(), Event::Close)
}

/// The column `stream` is at, or zero when `ncl-lib-streams` is not present.
fn column_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
) -> Result<usize, ObjectError> {
    let Some(function) = runtime.function(ctx, "NCL-EXT", "%STREAM-COLUMN") else {
        return Ok(0);
    };
    let column = funcall(ctx, runtime, function, &[stream])?;
    Ok(column
        .as_fixnum()
        .and_then(|column| usize::try_from(column).ok())
        .unwrap_or(0))
}

/// The limits that `*PRINT-RIGHT-MARGIN*` and `*PRINT-MISER-WIDTH*` set. A
/// variable that is unset or not a non-negative integer does not take part.
pub fn layout_limits(ctx: &mut ThreadContext, runtime: &Runtime) -> Limits {
    Limits {
        margin: width_variable(ctx, runtime, "*PRINT-RIGHT-MARGIN*").unwrap_or(DEFAULT_MARGIN),
        miser: width_variable(ctx, runtime, "*PRINT-MISER-WIDTH*"),
    }
}

fn width_variable(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Option<usize> {
    let value = variable_value(ctx, runtime, name).ok()?;
    let classified = classify_object(ctx, value);
    if let ObjectRef::Fixnum(width) = classified {
        return usize::try_from(width).ok();
    }
    if let ObjectRef::Bignum(word) = classified
        && !bignum_sign(ctx, Bignum::from_word(word)).ok()?
    {
        return Some(usize::MAX);
    }
    None
}

fn exit_marker(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    intern(ctx, runtime, "NCL-EXT", "%PPRINT-EXIT")
}

/// Take the next element of the innermost block's list, or the exit marker when
/// the block body must stop.
fn pop(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let (buffer, list, count) = FRAMES
        .with(|frames| {
            frames.borrow().iter().rev().find_map(|frame| {
                let list = frame.list.as_ref()?;
                Some((frame.buffer.get(), list.get(), frame.count))
            })
        })
        .ok_or(ObjectError::ControlError)?;
    let buffer = HeapRootedWord::new(ctx, buffer)?;
    let list = HeapRootedWord::new(ctx, list)?;
    let options = PrintOptions::from_specials(ctx, runtime).effective();
    if list.get() != Word::NIL && !list.get().is_cons() {
        write_text(ctx, runtime, &buffer, ". ")?;
        emit(ctx, runtime, list.get(), buffer.get(), options)?;
        return exit_marker(ctx, runtime);
    }
    if options.length().is_some_and(|length| count >= length.get()) {
        write_text(ctx, runtime, &buffer, "...")?;
        return exit_marker(ctx, runtime);
    }
    if count > 0 && options.circle() && has_circle_label(ctx, list.get()) {
        write_text(ctx, runtime, &buffer, ". ")?;
        emit(ctx, runtime, list.get(), buffer.get(), options)?;
        return exit_marker(ctx, runtime);
    }
    let (element, rest) = if list.get() == Word::NIL {
        (Word::NIL, Word::NIL)
    } else {
        (car(ctx, list.get())?, cdr(ctx, list.get())?)
    };
    FRAMES.with(|frames| {
        for frame in frames.borrow_mut().iter_mut().rev() {
            if let Some(list) = &frame.list {
                list.set(rest);
                frame.count += 1;
                break;
            }
        }
    });
    Ok(element)
}

fn exhausted() -> Result<bool, ObjectError> {
    FRAMES
        .with(|frames| {
            frames
                .borrow()
                .iter()
                .rev()
                .find_map(|frame| frame.list.as_ref())
                .map(|list| list.get() == Word::NIL)
        })
        .ok_or(ObjectError::ControlError)
}

pub fn pop_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    pop(ctx, runtime)
}

pub fn exhausted_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(if exhausted()? { Word::TRUE } else { Word::NIL })
}

/// The text of a prefix or suffix, which must be a string.
fn affix(ctx: &mut ThreadContext, string: Word) -> Result<String, ObjectError> {
    match string_characters(ctx, string) {
        Ok(characters) => Ok(characters.into_iter().collect()),
        Err(ObjectError::TypeError) => Err(string_type_error(ctx, string)),
        Err(error) => Err(error),
    }
}

/// `(%PPRINT-LOGICAL-BLOCK stream object prefix per-line-prefix suffix function)`.
pub fn logical_block_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = args.required(0)?;
    let list = args.required(1)?;
    let per_line = args.required(3)?;
    let prefix = if per_line == Word::NIL {
        args.required(2)?
    } else {
        per_line
    };
    let block = Block {
        prefix: affix(ctx, prefix)?,
        per_line: per_line != Word::NIL,
        suffix: affix(ctx, args.required(4)?)?,
    };
    let function = HeapRootedWord::new(ctx, args.required(5)?)?;
    logical_block(ctx, runtime, stream, list, &block, |ctx, buffer| {
        funcall(ctx, runtime, function.get(), &[buffer.get()]).map(drop)
    })?;
    Ok(Word::NIL)
}
