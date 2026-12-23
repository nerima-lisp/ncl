use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Package, Runtime, STRING_INPUT,
    STRING_OUTPUT, Stream, StreamKind, ThreadContext, Word, call_gray, car, cdr, classify_object,
    each_sink, is_gray, kind_of, make_simple_vector, make_stream, make_string, simple_vector_ref,
    simple_vector_set, state_kind, stream_from_args, stream_or_default, string_length,
    string_output_at_line_start, terpri_stream, with_root, write_character_to_leaf,
    write_string_to_stream,
};
use ncl_object::{LispError, ProgramError, symbol_package, with_roots};
use ncl_streams::stream_state;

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

fn index_value(value: Word) -> Result<usize, ObjectError> {
    value
        .as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(ObjectError::TypeError)
}

const fn checked_range(
    start: usize,
    end: usize,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    if start > end || end > length {
        return Err(ObjectError::TypeError);
    }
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
    let mut index = first_option;
    if !args.len().saturating_sub(index).is_multiple_of(2) {
        return Err(program_error(ctx, ProgramError::OddKeywordArguments));
    }
    let (mut supplied_start, mut supplied_end) = (None, None);
    let mut allow_other_keys = None;
    let mut unknown = false;
    while index < args.len() {
        let key = args.required(index)?;
        if !matches!(classify_object(ctx, key), ObjectRef::Symbol(_)) {
            return Err(program_error(ctx, ProgramError::UnknownKeyword));
        }
        let name = keyword_name(ctx, runtime, key).ok();
        let value = args.required(index + 1)?;
        match name.as_deref() {
            Some("START") => {
                supplied_start.get_or_insert(value);
            }
            Some("END") => {
                supplied_end.get_or_insert(value);
            }
            Some("ALLOW-OTHER-KEYS") => {
                allow_other_keys.get_or_insert(value != Word::NIL);
            }
            Some(_) | None => unknown = true,
        }
        index += 2;
    }
    if unknown && allow_other_keys != Some(true) {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    }
    let start = supplied_start.map(index_value).transpose()?.unwrap_or(0);
    let end = supplied_end
        .filter(|value| *value != Word::NIL)
        .map(index_value)
        .transpose()?
        .unwrap_or(length);
    checked_range(start, end, length)
}

/// The `&optional start end` range of `MAKE-STRING-INPUT-STREAM`.
fn optional_bounds(args: &BuiltinArgs<'_>, length: usize) -> Result<(usize, usize), ObjectError> {
    if args.len() > 3 {
        return Err(ObjectError::TypeError);
    }
    let start = index_value(args.required(1)?)?;
    let end = args
        .get(2)
        .filter(|value| *value != Word::NIL)
        .map(index_value)
        .transpose()?
        .unwrap_or(length);
    checked_range(start, end, length)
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
    let characters = ncl_arrays::string_text(ctx, source)?.ok_or(ObjectError::TypeError)?;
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
            optional_bounds(args, length)?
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
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (mut direction, _) = Package::from_word(package).intern(ctx, runtime, "OUTPUT")?;
    with_root(ctx, &mut direction, |ctx, direction| {
        let mut element_type = character_type(ctx, runtime)?;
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
    let stream = stream_from_args(args, 0)?;
    let state = stream_state(ctx, stream)?;
    if state_kind(ctx, state)? != StreamKind::StringOutput {
        return Err(ObjectError::TypeError);
    }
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
