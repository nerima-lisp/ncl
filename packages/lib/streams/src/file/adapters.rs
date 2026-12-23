use super::{
    BuiltinArgs, CLOSED, DATA, ExistsPolicy, FileStreamSpec, MissingPolicy, MultipleValues,
    ObjectError, ObjectRef, Runtime, StreamKind, ThreadContext, Word, classify_object,
    direction_word, ensure_open, exists_policy, file_path, format_word, make_file_stream,
    missing_policy, state_kind, stream_external_format, stream_from_args, stream_state,
    symbol_text, text,
};
use crate::character::attribute_source;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{FileError, LispError};
use ncl_object::{make_simple_vector, simple_vector_length, with_roots};
use ncl_streams::make_stream;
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
                MissingPolicy::Error => return Err(file_error(ctx, args, FileError::NotFound)),
                MissingPolicy::Create => {
                    fs::File::create(&path).map_err(|error| os_file_error(ctx, args, &error))?;
                }
            }
        }
        let values = [Word::fixnum(CLOSED), Word::fixnum(0)];
        let fields = [direction_word, element_type, format];
        return make_buffered_stream(ctx, runtime, fields, &values, false);
    }
    Err(ObjectError::TypeError)
}

/// Record a `FILE-ERROR` for the pathname argument of `OPEN`.
fn file_error(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>, kind: FileError) -> ObjectError {
    match args.required(0) {
        Ok(pathname) => {
            ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::FileError {
                kind,
                pathname,
            }));
            ObjectError::TypeError
        }
        Err(error) => error,
    }
}

fn os_file_error(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    error: &std::io::Error,
) -> ObjectError {
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => FileError::NotFound,
        std::io::ErrorKind::PermissionDenied => FileError::PermissionDenied,
        _ => FileError::InvalidPath, // check-added-lines: allow(wildcard) remaining filesystem errors are path errors
    };
    file_error(ctx, args, kind)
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
            MissingPolicy::Error => return Err(file_error(ctx, args, FileError::NotFound)),
            MissingPolicy::Create => {
                fs::File::create(path).map_err(|error| os_file_error(ctx, args, &error))?;
            }
        }
    }
    let mut file = fs::File::open(path).map_err(|error| os_file_error(ctx, args, &error))?;
    let interactive = file.is_terminal();
    let mut data = Vec::new();
    if !interactive {
        file.read_to_end(&mut data)
            .map_err(|error| os_file_error(ctx, args, &error))?;
    }
    let state_values = std::iter::once(Word::fixnum(StreamKind::FileInput.code()))
        .chain(std::iter::once(Word::fixnum(0)))
        .chain(data.into_iter().map(|byte| Word::fixnum(i64::from(byte))))
        .collect::<Vec<_>>();
    let fields = [direction, element_type, format];
    make_buffered_stream(ctx, runtime, fields, &state_values, interactive)
}

/// Make a stream over in-memory state from its direction, element type, and format.
fn make_buffered_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    fields: [Word; 3],
    state_values: &[Word],
    interactive: bool,
) -> Result<Word, ObjectError> {
    with_roots(ctx, &fields, |ctx, roots| {
        let direction = roots.first().ok_or(ObjectError::Layout)?;
        let element_type = roots.get(1).ok_or(ObjectError::Layout)?;
        let format = roots.get(2).ok_or(ObjectError::Layout)?;
        let state = make_simple_vector(ctx, runtime, state_values)?;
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
            MissingPolicy::Error => return Err(file_error(ctx, args, FileError::NotFound)),
            MissingPolicy::Create => {}
        }
    }
    let policy = exists_policy(ctx, args)?;
    if exists && policy == ExistsPolicy::Error {
        return Err(file_error(ctx, args, FileError::InvalidPath));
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
    let file = options
        .open(path)
        .map_err(|error| os_file_error(ctx, args, &error))?;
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
            MissingPolicy::Error => return Err(file_error(ctx, args, FileError::NotFound)),
            MissingPolicy::Create => {
                fs::File::create(path).map_err(|error| os_file_error(ctx, args, &error))?;
            }
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| os_file_error(ctx, args, &error))?;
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
