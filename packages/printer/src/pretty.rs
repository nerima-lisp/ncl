//! Logical blocks and the `PPRINT-*` operators.
//!
//! The outermost block of a target stream collects its body's output in a
//! string output stream and records the layout operators beside it. When that
//! block ends, [`layout::layout`] breaks the lines and writes the result to the
//! target. The block stack is per thread and holds a frame only while the
//! block's body runs.

mod layout;

use std::cell::RefCell;

use ncl_object::{
    BuiltinArgs, DoubleFloat, HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime,
    ThreadContext, Word, car, cdr, classify_object, make_string, string_length, string_ref,
};

use self::layout::{Event, Limits, NewlineKind, TabKind, layout};
use crate::PrintOptions;
use crate::builtins::{
    call_builtin, emit, funcall, intern, output_stream, variable_value, write_newline,
};
use crate::to_string::option_name;

/// The column the pretty printer breaks at when `*PRINT-RIGHT-MARGIN*` is nil.
const DEFAULT_MARGIN: usize = 80;

struct Frame {
    buffer: HeapRootedWord,
    /// The list `PPRINT-POP` has not consumed yet.
    list: HeapRootedWord,
    count: usize,
    /// The recorded layout operators; present on the frame that made `buffer`
    /// for pretty printing.
    events: Option<Vec<(usize, Event)>>,
}

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// The number of logical blocks whose body is running on this thread.
pub fn depth() -> usize {
    FRAMES.with(|frames| frames.borrow().len())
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

fn text_of(ctx: &ThreadContext, string: Word) -> Result<Vec<char>, ObjectError> {
    (0..string_length(ctx, string)?)
        .map(|index| string_ref(ctx, string, index))
        .collect()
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
    let options = PrintOptions::from_specials(ctx, runtime);
    if list.get() != Word::NIL && !list.get().is_cons() {
        return emit(ctx, runtime, list.get(), target.get(), options);
    }
    if options.level().is_some_and(|level| depth() >= level.get()) {
        return write_text(ctx, runtime, &target, "#");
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
        list,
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
    let text = text_of(ctx, string)?;
    let limits = limits(ctx, runtime)?;
    write_text(ctx, runtime, &target, &layout(&text, &events, limits))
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

fn limits(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Limits, ObjectError> {
    let mut width = |name: &str| -> Result<Option<usize>, ObjectError> {
        Ok(variable_value(ctx, runtime, name)?
            .as_fixnum()
            .and_then(|value| usize::try_from(value).ok()))
    };
    Ok(Limits {
        margin: width("*PRINT-RIGHT-MARGIN*")?.unwrap_or(DEFAULT_MARGIN),
        miser: width("*PRINT-MISER-WIDTH*")?,
    })
}

fn exit_marker(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    intern(ctx, runtime, "NCL-EXT", "%PPRINT-EXIT")
}

/// Take the next element of the innermost block's list, or the exit marker when
/// the block body must stop.
fn pop(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let (buffer, list, count) = FRAMES
        .with(|frames| {
            frames
                .borrow()
                .last()
                .map(|frame| (frame.buffer.get(), frame.list.get(), frame.count))
        })
        .ok_or(ObjectError::ControlError)?;
    let buffer = HeapRootedWord::new(ctx, buffer)?;
    let list = HeapRootedWord::new(ctx, list)?;
    let options = PrintOptions::from_specials(ctx, runtime);
    if options.length().is_some_and(|length| count >= length.get()) {
        write_text(ctx, runtime, &buffer, "...")?;
        return exit_marker(ctx, runtime);
    }
    if list.get() != Word::NIL && !list.get().is_cons() {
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
        if let Some(frame) = frames.borrow_mut().last_mut() {
            frame.count += 1;
            frame.list.set(rest);
        }
    });
    Ok(element)
}

fn exhausted() -> Result<bool, ObjectError> {
    FRAMES
        .with(|frames| {
            frames
                .borrow()
                .last()
                .map(|frame| frame.list.get() == Word::NIL)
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
        prefix: text_of(ctx, prefix)?.into_iter().collect(),
        per_line: per_line != Word::NIL,
        suffix: text_of(ctx, args.required(4)?)?.into_iter().collect(),
    };
    let function = HeapRootedWord::new(ctx, args.required(5)?)?;
    logical_block(ctx, runtime, stream, list, &block, |ctx, buffer| {
        funcall(ctx, runtime, function.get(), &[buffer.get()]).map(drop)
    })?;
    Ok(Word::NIL)
}

#[derive(Clone, Copy)]
enum ListStyle {
    Fill,
    Linear,
    Tabular,
}

fn print_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    style: ListStyle,
) -> Result<Word, ObjectError> {
    let stream = args.required(0)?;
    let list = args.required(1)?;
    let parentheses = args.get(2) != Some(Word::NIL);
    let increment = match args.get(4) {
        None | Some(Word::NIL) => 16,
        Some(size) => non_negative(size)?,
    };
    let block = Block {
        prefix: if parentheses { "(" } else { "" }.to_owned(),
        per_line: false,
        suffix: if parentheses { ")" } else { "" }.to_owned(),
    };
    logical_block(ctx, runtime, stream, list, &block, |ctx, buffer| {
        if exhausted()? {
            return Ok(());
        }
        loop {
            let element = pop(ctx, runtime)?;
            let element = HeapRootedWord::new(ctx, element)?;
            if element.get() == exit_marker(ctx, runtime)? {
                return Ok(());
            }
            let options = PrintOptions::from_specials(ctx, runtime);
            emit(ctx, runtime, element.get(), buffer.get(), options)?;
            if exhausted()? {
                return Ok(());
            }
            write_text(ctx, runtime, buffer, " ")?;
            let kind = match style {
                ListStyle::Linear => NewlineKind::Linear,
                ListStyle::Fill => NewlineKind::Fill,
                ListStyle::Tabular => {
                    let tab = Event::Tab {
                        kind: TabKind::SectionRelative,
                        column: 0,
                        increment,
                    };
                    record(ctx, runtime, buffer.get(), tab)?;
                    NewlineKind::Fill
                }
            };
            record(ctx, runtime, buffer.get(), Event::Newline(kind))?;
        }
    })?;
    Ok(Word::NIL)
}

pub fn pprint_fill(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    print_list(ctx, runtime, args, ListStyle::Fill)
}

pub fn pprint_linear(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    print_list(ctx, runtime, args, ListStyle::Linear)
}

pub fn pprint_tabular(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    print_list(ctx, runtime, args, ListStyle::Tabular)
}

fn non_negative(value: Word) -> Result<usize, ObjectError> {
    value
        .as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(ObjectError::TypeError)
}

/// The block buffer a layout operator on `stream` records into, when `stream`
/// is being pretty printed.
fn operator_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Option<Word>,
) -> Result<Option<Word>, ObjectError> {
    let stream = output_stream(ctx, runtime, stream)?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    if !PrintOptions::from_specials(ctx, runtime).pretty() {
        return Ok(None);
    }
    Ok(Some(stream.get()))
}

pub fn pprint_newline(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let kind = match option_name(ctx, runtime, args.required(0)?)?.as_deref() {
        Some("LINEAR") => NewlineKind::Linear,
        Some("FILL") => NewlineKind::Fill,
        Some("MISER") => NewlineKind::Miser,
        Some("MANDATORY") => NewlineKind::Mandatory,
        Some(_) | None => return Err(ObjectError::TypeError),
    };
    if let Some(stream) = operator_stream(ctx, runtime, args.get(1))? {
        record(ctx, runtime, stream, Event::Newline(kind))?;
    }
    Ok(Word::NIL)
}

pub fn pprint_indent(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let current = match option_name(ctx, runtime, args.required(0)?)?.as_deref() {
        Some("BLOCK") => false,
        Some("CURRENT") => true,
        Some(_) | None => return Err(ObjectError::TypeError),
    };
    let amount = indent_amount(ctx, args.required(1)?)?;
    if let Some(stream) = operator_stream(ctx, runtime, args.get(2))? {
        record(ctx, runtime, stream, Event::Indent { current, amount })?;
    }
    Ok(Word::NIL)
}

/// The indentation a `PPRINT-INDENT` real argument asks for, in whole columns.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ObjectRef is non-exhaustive; other object kinds are not reals"
)]
fn indent_amount(ctx: &ThreadContext, value: Word) -> Result<i64, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(amount) => Ok(amount),
        ObjectRef::DoubleFloat(amount) => {
            let amount = ncl_object::double_value(ctx, DoubleFloat::from_word(amount))?;
            format!("{:.0}", amount.round())
                .parse()
                .map_err(|_| ObjectError::TypeError)
        }
        ObjectRef::Ratio(_) | ObjectRef::Bignum(_) => Ok(0),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) only reals are indentations
    }
}

pub fn pprint_tab(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let kind = match option_name(ctx, runtime, args.required(0)?)?.as_deref() {
        Some("LINE") => TabKind::Line,
        Some("SECTION") => TabKind::Section,
        Some("LINE-RELATIVE") => TabKind::LineRelative,
        Some("SECTION-RELATIVE") => TabKind::SectionRelative,
        Some(_) | None => return Err(ObjectError::TypeError),
    };
    let column = non_negative(args.required(1)?)?;
    let increment = non_negative(args.required(2)?)?;
    if let Some(stream) = operator_stream(ctx, runtime, args.get(3))? {
        let tab = Event::Tab {
            kind,
            column,
            increment,
        };
        record(ctx, runtime, stream, tab)?;
    }
    Ok(Word::NIL)
}

/// `PPRINT`: a newline, then the object pretty printed, and no values.
pub fn pprint(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let stream = output_stream(ctx, runtime, args.get(1))?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    write_newline(ctx, runtime, stream.get())?;
    crate::builtins::with_specials(ctx, runtime, &[("*PRINT-PRETTY*", Word::TRUE)], |ctx| {
        let options = PrintOptions::from_specials(ctx, runtime)
            .with_pretty(true)
            .with_escape(true);
        emit(ctx, runtime, object.get(), stream.get(), options)
    })?;
    values.set(&[]);
    Ok(Word::NIL)
}
