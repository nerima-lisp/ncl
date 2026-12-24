//! The `PPRINT-*` operators, on top of the logical block machinery.

use ncl_object::{
    BuiltinArgs, HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext,
    Word, classify_object,
};

use super::layout::{Event, NewlineKind, TabKind};
use super::{Block, exhausted, exit_marker, logical_block, pop, record, write_text};
use crate::PrintOptions;
use crate::builtins::{emit, output_stream, with_specials, write_character};
use crate::dispatch::real_value;
use crate::to_string::option_name;
use crate::type_error::member_type_error;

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
            let marker = exit_marker(ctx, runtime)?;
            if element.get() == marker {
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

/// The name of a keyword, or `None` for every other object.
fn keyword_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<String>, ObjectError> {
    if matches!(classify_object(ctx, object), ObjectRef::Symbol(_)) {
        option_name(ctx, runtime, object)
    } else {
        Ok(None)
    }
}

pub fn pprint_newline(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let supplied = args.required(0)?;
    let name = keyword_name(ctx, runtime, supplied)?;
    let kind = match name.as_deref() {
        Some("LINEAR") => NewlineKind::Linear,
        Some("FILL") => NewlineKind::Fill,
        Some("MISER") => NewlineKind::Miser,
        Some("MANDATORY") => NewlineKind::Mandatory,
        Some(_) | None => {
            let kinds = ["LINEAR", "MISER", "FILL", "MANDATORY"];
            return Err(member_type_error(ctx, runtime, supplied, &kinds)?);
        }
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
fn indent_amount(ctx: &ThreadContext, value: Word) -> Result<i64, ObjectError> {
    if let Some(amount) = value.as_fixnum() {
        return Ok(amount);
    }
    let amount = real_value(ctx, value).ok_or(ObjectError::TypeError)?;
    format!("{:.0}", amount.round())
        .parse()
        .map_err(|_| ObjectError::TypeError)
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
    write_character(ctx, runtime, stream.get(), '\n')?;
    with_specials(ctx, runtime, &[("*PRINT-PRETTY*", Word::TRUE)], |ctx| {
        let options = PrintOptions::from_specials(ctx, runtime)
            .with_pretty(true)
            .with_escape(true);
        emit(ctx, runtime, object.get(), stream.get(), options)
    })?;
    values.set(&[]);
    Ok(Word::NIL)
}
