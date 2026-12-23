use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Package, Runtime, STRING_INPUT,
    STRING_OUTPUT, Stream, StreamKind, ThreadContext, Word, call_gray, car, cdr, classify_object,
    each_sink, is_gray, kind_of, make_simple_vector, make_stream, make_string, simple_vector_ref,
    simple_vector_set, state_kind, stream_from_args, stream_or_default, string_length,
    string_output_at_line_start, string_ref, with_root, write_character_to_leaf, write_to_stream,
};
use ncl_object::{symbol_package, with_roots};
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

pub fn bounds(
    ctx: &ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    first_option: usize,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let mut start = 0;
    let mut end = length;
    let mut index = first_option;
    if let Some(value) = args.get(index).and_then(Word::as_fixnum) {
        start = usize::try_from(value).map_err(|_| ObjectError::TypeError)?;
        if let Some(value) = args.get(index + 1).filter(|value| *value != Word::NIL) {
            let value = value.as_fixnum().ok_or(ObjectError::TypeError)?;
            end = usize::try_from(value).map_err(|_| ObjectError::TypeError)?;
        }
        if args.len() > index + 2 {
            return Err(ObjectError::TypeError);
        }
        return if start > end || end > length {
            Err(ObjectError::TypeError)
        } else {
            Ok((start, end))
        };
    }
    while index < args.len() {
        let name = keyword_name(ctx, runtime, args.get(index).ok_or(ObjectError::Layout)?)?;
        let value = args.get(index + 1).ok_or(ObjectError::TypeError)?;
        if name == "END" && value == Word::NIL {
            end = length;
            index += 2;
            continue;
        }
        let number = usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
            .map_err(|_| ObjectError::TypeError)?;
        match name.as_str() {
            "START" => start = number,
            "END" => end = number,
            _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown keyword
        }
        index += 2;
    }
    if start > end || end > length {
        return Err(ObjectError::TypeError);
    }
    Ok((start, end))
}

pub fn write_string_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?.into();
    let (start, end) = with_root(ctx, &mut stream, |ctx, _| {
        let length = string_length(ctx, args.required(0)?)?;
        bounds(ctx, runtime, args, 2, length)
    })?;
    let string = args.required(0)?;
    with_roots(ctx, &[string, stream], |ctx, roots| {
        for index in start..end {
            let string = roots.first().ok_or(ObjectError::Layout)?;
            let stream = roots.get(1).ok_or(ObjectError::Layout)?;
            let character = string_ref(ctx, **string, index)?;
            write_to_stream(ctx, runtime, Stream::from_word(**stream), character)?;
        }
        roots.first().map(|root| **root).ok_or(ObjectError::Layout)
    })
}

pub fn write_line_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?.into();
    let (start, end) = with_root(ctx, &mut stream, |ctx, _| {
        let length = string_length(ctx, args.required(0)?)?;
        bounds(ctx, runtime, args, 2, length)
    })?;
    let string = args.required(0)?;
    with_roots(ctx, &[string, stream], |ctx, roots| {
        for index in start..end {
            let string = roots.first().ok_or(ObjectError::Layout)?;
            let stream = roots.get(1).ok_or(ObjectError::Layout)?;
            let character = string_ref(ctx, **string, index)?;
            write_to_stream(ctx, runtime, Stream::from_word(**stream), character)?;
        }
        let stream = roots.get(1).ok_or(ObjectError::Layout)?;
        write_to_stream(ctx, runtime, Stream::from_word(**stream), '\n')?;
        roots.first().map(|root| **root).ok_or(ObjectError::Layout)
    })
}

pub fn terpri_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    write_to_stream(ctx, runtime, stream, '\n')?;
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
    let length = string_length(ctx, args.required(0)?)?;
    let (start, end) = bounds(ctx, runtime, args, 1, length)?;
    let string = args.required(0)?;
    with_root(ctx, &mut string.clone(), |ctx, string| {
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
