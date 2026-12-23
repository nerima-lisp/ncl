//! Stream predicates, `CLOSE`, and `FILE-POSITION`.

use super::{
    BuiltinArgs, CLOSED, DATA, MultipleValues, ObjectError, ObjectRef, POSITION, Runtime, Stream,
    StreamKind, ThreadContext, Word, classify_object, ensure_open, file_path, flush_file_stream,
    simple_vector_ref, simple_vector_set, state_kind, stream_from_args, stream_state, symbol_text,
};
use crate::character::{
    attribute_source, call_gray, element_type_of, external_format_of, gray_direction_matches,
    is_gray, is_gray_stream, position, resolve, set_position,
};
use ncl_object::simple_vector_length;
use ncl_streams::stream_direction;

fn file_byte_length(ctx: &ThreadContext, state: Word) -> Result<usize, ObjectError> {
    std::fs::metadata(file_path(ctx, state)?)
        .map_err(|_| ObjectError::Layout)?
        .len()
        .try_into()
        .map_err(|_| ObjectError::Layout)
}

pub fn close_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if is_gray(ctx, stream_from_args(args, 0)?) {
        return call_gray(ctx, runtime, "%CLOSE", &[args.required(0)?]);
    }
    let state = stream_state(ctx, stream_from_args(args, 0)?)?;
    // Closing a closed stream is permitted and has nothing left to flush.
    if state_kind(ctx, state)? != StreamKind::Closed {
        flush_file_stream(ctx, state)?;
        simple_vector_set(ctx, state, 0, Word::fixnum(CLOSED))?;
    }
    Ok(Word::TRUE)
}

pub fn file_position_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let leaf = resolve(ctx, stream_from_args(args, 0)?)?;
    if is_gray(ctx, leaf) {
        let mut arguments: Vec<Word> = vec![leaf.into()];
        arguments.extend(args.get(1));
        return call_gray(ctx, runtime, "STREAM-FILE-POSITION", &arguments);
    }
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
    if kind == StreamKind::StringOutput {
        return string_output_position(ctx, state, args.get(1));
    }
    // A string input stream reports positions relative to its `:start`.
    let (origin, limit) = if kind == StreamKind::StringInput {
        (position(ctx, state, 4)?, position(ctx, state, 3)?)
    } else if matches!(kind, StreamKind::FileOutput | StreamKind::FileIo) {
        (0, usize::MAX)
    } else {
        (0, simple_vector_length(ctx, state)?.saturating_sub(DATA))
    };
    if let Some(designator) = args.get(1) {
        let target = if let Some(offset) = designator.as_fixnum() {
            usize::try_from(offset)
                .ok()
                .and_then(|offset| origin.checked_add(offset))
                .filter(|target| *target <= limit)
                .ok_or(ObjectError::TypeError)?
        } else {
            match symbol_text(ctx, designator)?.as_str() {
                "START" => origin,
                "END" if matches!(kind, StreamKind::FileOutput | StreamKind::FileIo) => {
                    flush_file_stream(ctx, state)?;
                    file_byte_length(ctx, state)?
                }
                "END" => limit,
                _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) not a position
            }
        };
        set_position(ctx, state, POSITION, target)?;
    }
    let current = position(ctx, state, POSITION)?;
    Ok(Word::fixnum(
        i64::try_from(current.saturating_sub(origin)).map_err(|_| ObjectError::Layout)?,
    ))
}

/// A string output stream only appends, so the end is the only reachable position.
fn string_output_position(
    ctx: &ThreadContext,
    state: Word,
    designator: Option<Word>,
) -> Result<Word, ObjectError> {
    let current = position(ctx, state, POSITION)?;
    let Some(designator) = designator else {
        return Ok(Word::fixnum(
            i64::try_from(current).map_err(|_| ObjectError::Layout)?,
        ));
    };
    let target = if let Some(offset) = designator.as_fixnum() {
        usize::try_from(offset).map_err(|_| ObjectError::TypeError)?
    } else {
        match symbol_text(ctx, designator)?.as_str() {
            "START" => 0,
            "END" => current,
            _ => return Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) not a position
        }
    };
    Ok(if target == current {
        Word::TRUE
    } else {
        Word::NIL
    })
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
    let stream = resolve(ctx, Stream::from_word(stream))?;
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
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if is_gray(ctx, stream_from_args(args, 0)?) {
        return call_gray(ctx, runtime, "%OPEN-STREAM-P", &[args.required(0)?]);
    }
    let state = stream_state(ctx, stream_from_args(args, 0)?)?;
    if simple_vector_ref(ctx, state, 0)?.as_fixnum() == Some(CLOSED) {
        Ok(Word::NIL)
    } else {
        Ok(Word::TRUE)
    }
}

pub fn interactive_stream_p_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = resolve(ctx, stream_from_args(args, 0)?)?;
    if is_gray(ctx, stream) {
        return if is_gray_stream(ctx, runtime, stream.into())? {
            Ok(Word::NIL)
        } else {
            Err(ObjectError::TypeError)
        };
    }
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

/// `(stream-error-stream condition)`: the first slot of a `STREAM-ERROR`.
pub fn stream_error_stream_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = args.required(0)?;
    if !matches!(classify_object(ctx, condition), ObjectRef::Instance(_)) {
        ctx.set_pending_lisp_error(ncl_object::LispError::TypeError {
            datum: condition,
            expected: ncl_object::ObjectType::Instance,
        });
        return Err(ObjectError::TypeError);
    }
    ncl_object::slot_ref(ctx, ncl_object::Instance::from_word(condition), 0)
}
