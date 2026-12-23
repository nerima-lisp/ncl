use super::{
    BuiltinArgs, CLOSED, DATA, ExistsPolicy, FileStreamSpec, MissingPolicy, MultipleValues,
    ObjectError, ObjectRef, POSITION, Runtime, Stream, StreamKind, ThreadContext, Word,
    classify_object, direction_word, ensure_open, exists_policy, file_path, flush_file_stream,
    format_word, make_file_stream, missing_policy, simple_vector_ref, simple_vector_set,
    state_kind, stream_external_format, stream_from_args, stream_state, symbol_text, text,
};
use crate::character::{
    attribute_source, element_type_of, external_format_of, gray_direction_matches, is_gray,
    is_gray_stream,
};
use ncl_object::{make_simple_vector, simple_vector_length, with_roots};
use ncl_streams::{make_stream, stream_direction};
use std::fs;
use std::io::{IsTerminal, Read};

#[derive(Clone, Copy)]
struct OpenFileSpec<'a> {
    path_word: Word,
    direction: Word,
    format: Word,
    element_type: Word,
    path: &'a str,
    exists: bool,
}

/// Open a file using a string namestring and the supplied stream options.
///
/// # Errors
/// Returns an error when the arguments or file operation are invalid.
pub fn open_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // Interning can collect, so this comes before any other argument is read.
    let element_type = match crate::file::option(ctx, args, "ELEMENT-TYPE")? {
        Some(word) if !is_default_keyword(ctx, word)? => Some(word),
        Some(_) | None => None,
    };
    let element_type = match element_type {
        Some(word) => word,
        None => crate::character::character_type(ctx, runtime)?,
    };
    let path = text(ctx, args.required(0)?)?;
    let path_word = args.required(0)?;
    let (direction_word, direction) = direction_word(ctx, args)?;
    let exists = fs::metadata(&path).is_ok();
    let format = format_word(ctx, args)?;
    if direction.eq_ignore_ascii_case("INPUT") {
        return open_input_adapter(
            ctx,
            runtime,
            args,
            OpenFileSpec {
                path_word,
                direction: direction_word,
                format,
                element_type,
                path: &path,
                exists,
            },
        );
    }
    if direction.eq_ignore_ascii_case("OUTPUT") {
        return open_output_adapter(
            ctx,
            runtime,
            args,
            OpenFileSpec {
                path_word,
                direction: direction_word,
                format,
                element_type,
                path: &path,
                exists,
            },
        );
    }
    if direction.eq_ignore_ascii_case("IO") {
        return open_io_adapter(
            ctx,
            runtime,
            args,
            OpenFileSpec {
                path_word,
                direction: direction_word,
                format,
                element_type,
                path: &path,
                exists,
            },
        );
    }
    if direction.eq_ignore_ascii_case("PROBE") {
        // PROBE yields a closed stream, and NIL for a missing file by default.
        if !exists {
            match missing_policy(ctx, args, MissingPolicy::Nil)? {
                MissingPolicy::Nil => return Ok(Word::NIL),
                MissingPolicy::Error => return Err(ObjectError::Layout),
                MissingPolicy::Create => {
                    fs::File::create(&path).map_err(|_| ObjectError::Layout)?;
                }
            }
        }
        let spec = OpenFileSpec {
            path_word,
            direction: direction_word,
            format,
            element_type,
            path: &path,
            exists: true,
        };
        let stream = Stream::from_word(open_input_adapter(ctx, runtime, args, spec)?);
        let state = stream_state(ctx, stream)?;
        simple_vector_set(ctx, state, 0, Word::fixnum(CLOSED))?;
        return Ok(stream.into());
    }
    Err(ObjectError::TypeError)
}

fn is_default_keyword(ctx: &ThreadContext, word: Word) -> Result<bool, ObjectError> {
    Ok(matches!(classify_object(ctx, word), ObjectRef::Symbol(_))
        && symbol_text(ctx, word)? == "DEFAULT")
}

fn open_input_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    spec: OpenFileSpec<'_>,
) -> Result<Word, ObjectError> {
    let OpenFileSpec {
        path_word: _,
        direction,
        format,
        element_type,
        path,
        exists,
    } = spec;
    let missing = missing_policy(ctx, args, MissingPolicy::Error)?;
    if !exists {
        match missing {
            MissingPolicy::Nil => return Ok(Word::NIL),
            MissingPolicy::Error => return Err(ObjectError::Layout),
            MissingPolicy::Create => {
                fs::File::create(path).map_err(|_| ObjectError::Layout)?;
            }
        }
    }
    let mut file = fs::File::open(path).map_err(|_| ObjectError::Layout)?;
    let interactive = file.is_terminal();
    let mut data = Vec::new();
    if !interactive {
        file.read_to_end(&mut data)
            .map_err(|_| ObjectError::Layout)?;
    }
    let state_values = std::iter::once(Word::fixnum(StreamKind::FileInput.code()))
        .chain(std::iter::once(Word::fixnum(0)))
        .chain(data.into_iter().map(|byte| Word::fixnum(i64::from(byte))))
        .collect::<Vec<_>>();
    with_roots(ctx, &[direction, element_type, format], |ctx, roots| {
        let direction = roots.first().ok_or(ObjectError::Layout)?;
        let element_type = roots.get(1).ok_or(ObjectError::Layout)?;
        let format = roots.get(2).ok_or(ObjectError::Layout)?;
        let state = make_simple_vector(ctx, runtime, &state_values)?;
        Ok(make_stream(
            ctx,
            runtime,
            **direction,
            **element_type,
            **format,
            state,
            if interactive { Word::TRUE } else { Word::NIL },
        )?
        .into())
    })
}

fn open_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    spec: OpenFileSpec<'_>,
) -> Result<Word, ObjectError> {
    let OpenFileSpec {
        path_word,
        direction,
        format,
        element_type,
        path,
        exists,
    } = spec;
    let missing = missing_policy(ctx, args, MissingPolicy::Create)?;
    if !exists {
        match missing {
            MissingPolicy::Nil => return Ok(Word::NIL),
            MissingPolicy::Error => return Err(ObjectError::Layout),
            MissingPolicy::Create => {}
        }
    }
    let policy = exists_policy(ctx, args)?;
    if exists && policy == ExistsPolicy::Error {
        return Err(ObjectError::TypeError);
    }
    if exists && policy == ExistsPolicy::Nil {
        return Ok(Word::NIL);
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true);
    let position = if policy == ExistsPolicy::Append {
        options.append(true);
        fs::metadata(path).map_err(|_| ObjectError::Layout)?.len()
    } else {
        if policy == ExistsPolicy::Supersede {
            options.truncate(true);
        }
        0
    };
    let file = options.open(path).map_err(|_| ObjectError::Layout)?;
    let interactive = file.is_terminal();
    drop(file);
    make_file_stream(
        ctx,
        runtime,
        FileStreamSpec {
            path: path_word,
            direction,
            element_type,
            format,
            kind: StreamKind::FileOutput,
            position: usize::try_from(position).map_err(|_| ObjectError::Layout)?,
            implementation: if interactive { Word::TRUE } else { Word::NIL },
        },
    )
}

fn open_io_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    spec: OpenFileSpec<'_>,
) -> Result<Word, ObjectError> {
    let OpenFileSpec {
        path_word,
        direction,
        format,
        element_type,
        path,
        exists,
    } = spec;
    let missing = missing_policy(ctx, args, MissingPolicy::Error)?;
    if !exists {
        match missing {
            MissingPolicy::Nil => return Ok(Word::NIL),
            MissingPolicy::Error => return Err(ObjectError::Layout),
            MissingPolicy::Create => {
                fs::File::create(path).map_err(|_| ObjectError::Layout)?;
            }
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| ObjectError::Layout)?;
    let interactive = file.is_terminal();
    drop(file);
    make_file_stream(
        ctx,
        runtime,
        FileStreamSpec {
            path: path_word,
            direction,
            element_type,
            format,
            kind: StreamKind::FileIo,
            position: 0,
            implementation: if interactive { Word::TRUE } else { Word::NIL },
        },
    )
}

pub fn close_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let state = stream_state(ctx, stream_from_args(args, 0)?)?;
    ensure_open(ctx, state)?;
    flush_file_stream(ctx, state)?;
    simple_vector_set(ctx, state, 0, Word::fixnum(CLOSED))?;
    Ok(Word::TRUE)
}

pub fn file_position_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let Some(stream) = attribute_source(ctx, stream_from_args(args, 0)?)? else {
        return Ok(Word::fixnum(0));
    };
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    let kind = state_kind(ctx, state)?;
    if matches!(
        kind,
        StreamKind::TwoWay | StreamKind::Echo | StreamKind::Concatenated
    ) {
        return Ok(Word::NIL);
    }
    if let Some(position) = args.get(1) {
        let position = usize::try_from(position.as_fixnum().ok_or(ObjectError::TypeError)?)
            .map_err(|_| ObjectError::TypeError)?;
        if kind != StreamKind::FileOutput
            && kind != StreamKind::FileIo
            && position > simple_vector_length(ctx, state)?.saturating_sub(DATA)
        {
            return Err(ObjectError::TypeError);
        }
        simple_vector_set(
            ctx,
            state,
            POSITION,
            Word::fixnum(i64::try_from(position).map_err(|_| ObjectError::Layout)?),
        )?;
    }
    simple_vector_ref(ctx, state, POSITION)
}

pub fn file_length_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let Some(stream) = attribute_source(ctx, stream_from_args(args, 0)?)? else {
        return Ok(Word::fixnum(0));
    };
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    let kind = state_kind(ctx, state)?;
    let length = if kind == StreamKind::FileOutput || kind == StreamKind::FileIo {
        fs::metadata(file_path(ctx, state)?)
            .map_err(|_| ObjectError::Layout)?
            .len()
            .try_into()
            .map_err(|_| ObjectError::Layout)?
    } else if matches!(kind, StreamKind::Data | StreamKind::FileInput) {
        simple_vector_length(ctx, state)?.saturating_sub(DATA)
    } else {
        return Err(ObjectError::TypeError);
    };
    Ok(Word::fixnum(
        i64::try_from(length).map_err(|_| ObjectError::Layout)?,
    ))
}

pub fn file_string_length_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let Some(stream) = attribute_source(ctx, stream_from_args(args, 0)?)? else {
        return Ok(Word::fixnum(1));
    };
    if stream_external_format(ctx, stream)? != Word::NIL {
        return Err(ObjectError::TypeError);
    }
    let length = if let Some(code) = args.required(1)?.as_character() {
        char::from_u32(code)
            .ok_or(ObjectError::TypeError)?
            .len_utf8()
    } else {
        text(ctx, args.required(1)?)?.len()
    };
    Ok(Word::fixnum(
        i64::try_from(length).map_err(|_| ObjectError::Layout)?,
    ))
}

pub fn streamp_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let word = args.required(0)?;
    let stream = match classify_object(ctx, word) {
        ObjectRef::Stream(_) => true,
        ObjectRef::Instance(_) => is_gray_stream(ctx, runtime, word)?,
        _ => false, // check-added-lines: allow(wildcard) every other object is not a stream
    };
    Ok(if stream { Word::TRUE } else { Word::NIL })
}

pub fn stream_direction_matches(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    expected: &str,
) -> Result<bool, ObjectError> {
    let stream = crate::character::resolve(ctx, Stream::from_word(stream))?;
    if is_gray(ctx, stream) {
        return gray_direction_matches(ctx, runtime, stream.into(), expected);
    }
    let direction = stream_direction(ctx, stream)?;
    if direction == Word::NIL {
        return Ok(expected == "INPUT");
    }
    let direction = symbol_text(ctx, direction)?;
    Ok(direction.eq_ignore_ascii_case(expected) || direction.eq_ignore_ascii_case("IO"))
}

pub fn input_stream_p_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if stream_direction_matches(ctx, runtime, args.required(0)?, "INPUT")? {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

pub fn output_stream_p_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if stream_direction_matches(ctx, runtime, args.required(0)?, "OUTPUT")? {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

pub fn open_stream_p_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let state = stream_state(ctx, stream_from_args(args, 0)?)?;
    if simple_vector_ref(ctx, state, 0)?.as_fixnum() == Some(CLOSED) {
        Ok(Word::NIL)
    } else {
        Ok(Word::TRUE)
    }
}

pub fn interactive_stream_p_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = crate::character::resolve(ctx, stream_from_args(args, 0)?)?;
    let implementation = ncl_streams::stream_implementation(ctx, stream)?;
    Ok(if implementation == Word::TRUE {
        Word::TRUE
    } else {
        Word::NIL
    })
}

pub fn stream_element_type_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    element_type_of(ctx, runtime, stream_from_args(args, 0)?)
}

pub fn stream_external_format_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    external_format_of(ctx, runtime, stream_from_args(args, 0)?)
}
