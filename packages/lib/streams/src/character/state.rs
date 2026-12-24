use super::{
    BuiltinArgs, CLOSED, ObjectError, ObjectRef, Runtime, STRING_INPUT, STRING_OUTPUT, Stream,
    ThreadContext, Word, classify_object, is_gray_stream, simple_vector_ref, simple_vector_set,
};
use crate::type_error::type_error;
use ncl_object::ObjectType;

const FILE_IO: i64 = -5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamKind {
    Data,
    /// A file opened for input; its contents are buffered like [`Self::Data`].
    FileInput,
    StringInput,
    StringOutput,
    FileOutput,
    FileIo,
    Closed,
    StandardInput,
    StandardOutput,
    StandardError,
    StandardTwoWay,
    Broadcast,
    TwoWay,
    Echo,
    Concatenated,
    Synonym,
}

impl StreamKind {
    pub(crate) const fn code(self) -> i64 {
        match self {
            Self::Data => 0,
            Self::FileInput => -15,
            Self::StringInput => STRING_INPUT,
            Self::StringOutput => STRING_OUTPUT,
            Self::FileOutput => super::FILE_OUTPUT,
            Self::FileIo => FILE_IO,
            Self::Closed => CLOSED,
            Self::StandardInput => -6,
            Self::StandardOutput => -7,
            Self::StandardError => -8,
            Self::StandardTwoWay => -9,
            Self::Broadcast => -10,
            Self::TwoWay => -11,
            Self::Echo => -12,
            Self::Concatenated => -13,
            Self::Synonym => -14,
        }
    }
}

pub fn pass_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect()
}

/// The stream at `index`, or a type error naming the argument that is not a stream.
pub fn stream_from_args(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
) -> Result<Stream, ObjectError> {
    let word = args.required(index)?;
    let valid = match classify_object(ctx, word) {
        ObjectRef::Stream(_) => true,
        ObjectRef::Instance(_) => is_gray_stream(ctx, runtime, word)?,
        _ => false, // check-added-lines: allow(wildcard) every other object is not a stream
    };
    // The check of an instance calls Lisp, so the argument is read again.
    let word = args.required(index)?;
    if valid {
        Ok(Stream::from_word(word))
    } else {
        Err(type_error(ctx, word, ObjectType::Stream))
    }
}

pub fn stream_or_default(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
    name: &str,
) -> Result<Stream, ObjectError> {
    match args.get(index) {
        Some(word) if word == Word::TRUE => crate::standard::lookup(ctx, runtime, "*TERMINAL-IO*"),
        Some(word) if word != Word::NIL => stream_from_args(ctx, runtime, args, index),
        Some(_) | None => crate::standard::lookup(ctx, runtime, name),
    }
}

pub fn state_kind(ctx: &ThreadContext, state: Word) -> Result<StreamKind, ObjectError> {
    kind_from_code(simple_vector_ref(ctx, state, 0)?.as_fixnum())
}

/// The kind of a stream before `CLOSE`, which leaves it in the slot after the closed marker.
pub fn opened_kind(ctx: &ThreadContext, state: Word) -> Result<StreamKind, ObjectError> {
    let kind = state_kind(ctx, state)?;
    if kind == StreamKind::Closed {
        return kind_from_code(simple_vector_ref(ctx, state, 1)?.as_fixnum());
    }
    Ok(kind)
}

const fn kind_from_code(code: Option<i64>) -> Result<StreamKind, ObjectError> {
    match code {
        Some(0) => Ok(StreamKind::Data),
        Some(value) if value == StreamKind::FileInput.code() => Ok(StreamKind::FileInput),
        Some(value) if value == STRING_INPUT => Ok(StreamKind::StringInput),
        Some(value) if value == STRING_OUTPUT => Ok(StreamKind::StringOutput),
        Some(value) if value == super::FILE_OUTPUT => Ok(StreamKind::FileOutput),
        Some(value) if value == FILE_IO => Ok(StreamKind::FileIo),
        Some(value) if value == CLOSED => Ok(StreamKind::Closed),
        Some(value) if value == StreamKind::StandardInput.code() => Ok(StreamKind::StandardInput),
        Some(value) if value == StreamKind::StandardOutput.code() => Ok(StreamKind::StandardOutput),
        Some(value) if value == StreamKind::StandardError.code() => Ok(StreamKind::StandardError),
        Some(value) if value == StreamKind::StandardTwoWay.code() => Ok(StreamKind::StandardTwoWay),
        Some(value) if value == StreamKind::Broadcast.code() => Ok(StreamKind::Broadcast),
        Some(value) if value == StreamKind::TwoWay.code() => Ok(StreamKind::TwoWay),
        Some(value) if value == StreamKind::Echo.code() => Ok(StreamKind::Echo),
        Some(value) if value == StreamKind::Concatenated.code() => Ok(StreamKind::Concatenated),
        Some(value) if value == StreamKind::Synonym.code() => Ok(StreamKind::Synonym),
        Some(value) => invalid_stream_kind(value),
        None => Err(ObjectError::Layout),
    }
}

const fn invalid_stream_kind(_value: i64) -> Result<StreamKind, ObjectError> {
    Err(ObjectError::Layout)
}

pub fn ensure_open(ctx: &ThreadContext, state: Word) -> Result<(), ObjectError> {
    if simple_vector_ref(ctx, state, 0)?.as_fixnum() == Some(CLOSED) {
        return Err(ObjectError::TypeError);
    }
    Ok(())
}

pub fn position(ctx: &ThreadContext, state: Word, index: usize) -> Result<usize, ObjectError> {
    usize::try_from(
        simple_vector_ref(ctx, state, index)?
            .as_fixnum()
            .ok_or(ObjectError::Layout)?,
    )
    .map_err(|_| ObjectError::Layout)
}

pub fn set_position(
    ctx: &mut ThreadContext,
    state: Word,
    index: usize,
    value: usize,
) -> Result<(), ObjectError> {
    simple_vector_set(
        ctx,
        state,
        index,
        Word::fixnum(i64::try_from(value).map_err(|_| ObjectError::Layout)?),
    )
}
