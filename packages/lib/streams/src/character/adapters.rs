use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Package, Runtime, STRING_INPUT,
    STRING_OUTPUT, Stream, StreamKind, ThreadContext, Word, call_gray, car, cdr, classify_object,
    each_sink, is_gray, kind_of, make_simple_vector, make_stream, make_string, simple_vector_ref,
    simple_vector_set, stream_from_args, stream_or_default, string_length,
    string_output_at_line_start, terpri_stream, with_root, write_character_to_leaf,
    write_string_to_stream,
};
use ncl_object::{LispError, ObjectType, ProgramError, symbol_package, with_roots};
use ncl_streams::stream_state;

use crate::type_error::{index_error, named_type_error, type_error};

pub fn character_type(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package)
        .intern(ctx, runtime, "CHARACTER")?
        .0)
}

fn keyword_name(ctx: &ThreadContext, runtime: &Runtime, word: Word) -> Result<String, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Err(ObjectError::TypeError);
    };
    let keyword_package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::TypeError)?;
    if symbol_package(ctx, symbol)? != keyword_package {
        return Err(ObjectError::TypeError);
    }
    let name = ncl_object::symbol_name(ctx, symbol)?;
    (0..ncl_object::string_length(ctx, name)?)
        .map(|index| ncl_object::string_ref(ctx, name, index))
        .collect()
}

const fn program_error(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}

/// The values of the keyword arguments `names` from `first`, leftmost occurrences first.
pub fn keyword_values<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    first: usize,
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    if !args.len().saturating_sub(first).is_multiple_of(2) {
        return Err(program_error(ctx, ProgramError::OddKeywordArguments));
    }
    let mut values = [None; N];
    let mut allow_other_keys = None;
    let mut unknown = false;
    for index in (first..args.len()).step_by(2) {
        let key = args.required(index)?;
        if !matches!(classify_object(ctx, key), ObjectRef::Symbol(_)) {
            return Err(program_error(ctx, ProgramError::UnknownKeyword));
        }
        let name = keyword_name(ctx, runtime, key).ok();
        let value = args.required(index + 1)?;
        let known = names
            .iter()
            .zip(&mut values)
            .find(|(known, _)| Some(**known) == name.as_deref());
        if let Some((_, supplied)) = known {
            supplied.get_or_insert(value);
        } else if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
        } else {
            unknown = true;
        }
    }
    if unknown && allow_other_keys != Some(true) {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    }
    Ok(values)
}

fn index_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
    limit: usize,
) -> Result<usize, ObjectError> {
    value
        .as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value <= limit)
        .ok_or_else(|| index_error(ctx, runtime, value, limit))
}

/// The `[start, end)` range that bounding index designators name in `length` elements.
fn range(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    start: Option<Word>,
    end: Option<Word>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let end = match end {
        Some(end) if end != Word::NIL => index_value(ctx, runtime, end, length)?,
        Some(_) | None => length,
    };
    let start = match start {
        Some(start) => index_value(ctx, runtime, start, end)?,
        None => 0,
    };
    Ok((start, end))
}

/// The `[start, end)` range named by the `:START` and `:END` pairs from `first_option`.
pub fn bounds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    first_option: usize,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let [start, end] = keyword_values(ctx, runtime, args, first_option, ["START", "END"])?;
    range(ctx, runtime, start, end, length)
}

/// The `&optional start end` range of `MAKE-STRING-INPUT-STREAM`.
fn optional_bounds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    if args.len() > 3 {
        let error = ProgramError::WrongNumberOfArguments {
            minimum: 1,
            maximum: Some(3),
        };
        return Err(program_error(ctx, error));
    }
    range(ctx, runtime, args.get(1), args.get(2), length)
}

/// `source` as a simple string, which is what the stream layer reads.
fn simple_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: Word,
) -> Result<Word, ObjectError> {
    if matches!(classify_object(ctx, source), ObjectRef::String(_)) {
        return Ok(source);
    }
    let Some(characters) = ncl_arrays::string_text(ctx, source)? else {
        return Err(type_error(ctx, source, ObjectType::String));
    };
    make_string(ctx, runtime, &characters)
}

/// Write the designated part of the string argument, returning the argument.
fn write_string_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    newline: bool,
) -> Result<Word, ObjectError> {
    let mut stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?.into();
    let (text, start, end) = with_root(ctx, &mut stream, |ctx, _| {
        let text = simple_string(ctx, runtime, args.required(0)?)?;
        let (start, end) = bounds(ctx, runtime, args, 2, string_length(ctx, text)?)?;
        Ok((text, start, end))
    })?;
    with_roots(ctx, &[args.required(0)?, stream, text], |ctx, roots| {
        let stream = roots.get(1).ok_or(ObjectError::Layout)?;
        let text = roots.get(2).ok_or(ObjectError::Layout)?;
        let target = Stream::from_word(**stream);
        write_string_to_stream(ctx, runtime, target, **text, start, end)?;
        if newline {
            terpri_stream(ctx, runtime, Stream::from_word(**stream))?;
        }
        roots.first().map(|root| **root).ok_or(ObjectError::Layout)
    })
}

pub fn write_string_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    write_string_argument(ctx, runtime, args, false)
}

pub fn write_line_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    write_string_argument(ctx, runtime, args, true)
}

pub fn terpri_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    terpri_stream(ctx, runtime, stream)?;
    Ok(Word::NIL)
}

pub fn fresh_line_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    let mut wrote = false;
    each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
        if is_gray(ctx, leaf) {
            wrote |= call_gray(ctx, runtime, "STREAM-FRESH-LINE", &[leaf.into()])? != Word::NIL;
            return Ok(());
        }
        // The column of other sinks is not tracked, so they always receive a newline.
        if kind_of(ctx, leaf)? == StreamKind::StringOutput
            && string_output_at_line_start(ctx, leaf)?
        {
            return Ok(());
        }
        wrote = true;
        write_character_to_leaf(ctx, runtime, leaf, '\n')
    })?;
    Ok(if wrote { Word::TRUE } else { Word::NIL })
}

pub fn make_string_input_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut string = simple_string(ctx, runtime, args.required(0)?)?;
    with_root(ctx, &mut string, |ctx, string| {
        let length = string_length(ctx, *string)?;
        let (start, end) = if args.get(1).and_then(Word::as_fixnum).is_some() {
            optional_bounds(ctx, runtime, args, length)?
        } else {
            bounds(ctx, runtime, args, 1, length)?
        };
        let mut element_type = character_type(ctx, runtime)?;
        with_root(ctx, &mut element_type, |ctx, element_type| {
            let state = make_simple_vector(
                ctx,
                runtime,
                &[
                    Word::fixnum(STRING_INPUT),
                    Word::fixnum(i64::try_from(start).map_err(|_| ObjectError::Layout)?),
                    *string,
                    Word::fixnum(i64::try_from(end).map_err(|_| ObjectError::Layout)?),
                    Word::fixnum(i64::try_from(start).map_err(|_| ObjectError::Layout)?),
                ],
            )?;
            Ok(make_stream(
                ctx,
                runtime,
                Word::NIL,
                *element_type,
                Word::NIL,
                state,
                Word::NIL,
            )?
            .into())
        })
    })
}

pub fn make_string_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (mut direction, _) = Package::from_word(package).intern(ctx, runtime, "OUTPUT")?;
    with_root(ctx, &mut direction, |ctx, direction| {
        let character = character_type(ctx, runtime)?;
        let [element_type] = keyword_values(ctx, runtime, args, 0, ["ELEMENT-TYPE"])?;
        let mut element_type = element_type.unwrap_or(character);
        with_root(ctx, &mut element_type, |ctx, element_type| {
            let state = make_simple_vector(
                ctx,
                runtime,
                &[Word::fixnum(STRING_OUTPUT), Word::fixnum(0), Word::NIL],
            )?;
            Ok(make_stream(
                ctx,
                runtime,
                *direction,
                *element_type,
                Word::NIL,
                state,
                Word::NIL,
            )?
            .into())
        })
    })
}

pub fn get_output_stream_string_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, 0)?;
    if is_gray(ctx, stream) || kind_of(ctx, stream)? != StreamKind::StringOutput {
        let name = "STRING-STREAM";
        return Err(named_type_error(ctx, runtime, stream.into(), name));
    }
    let state = stream_state(ctx, stream)?;
    let mut list = simple_vector_ref(ctx, state, 2)?;
    let mut characters = Vec::new();
    while list != Word::NIL {
        let value = car(ctx, list)?;
        let character = if let ObjectRef::Character(code) = classify_object(ctx, value) {
            char::from_u32(code).ok_or(ObjectError::Layout)?
        } else {
            return Err(ObjectError::Layout);
        };
        characters.push(character);
        list = cdr(ctx, list)?;
    }
    characters.reverse();
    simple_vector_set(ctx, state, 1, Word::fixnum(0))?;
    simple_vector_set(ctx, state, 2, Word::NIL)?;
    make_string(ctx, runtime, &characters)
}
