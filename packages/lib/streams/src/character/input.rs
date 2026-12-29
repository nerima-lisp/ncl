use super::{
    BuiltinArgs, DATA, MultipleValues, ObjectError, ObjectRef, POSITION, Runtime, Stream,
    StreamKind, ThreadContext, Unit, Word, call_gray, call_gray_values, classify_object,
    ensure_open, gray_input, is_gray, make_string, next_unit, peek_unit, position, resolve,
    set_position, simple_vector_length, simple_vector_ref, simple_vector_set, state_kind, stream_from_args,
    stream_or_default, stream_state, string_length, string_ref, unread,
};
use crate::type_error::type_error;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{LispError, ObjectType, with_root};
use ncl_readtables::{Readtable, has_whitespace_syntax};

pub fn string_output_at_line_start(
    ctx: &ThreadContext,
    stream: Stream,
) -> Result<bool, ObjectError> {
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    if state_kind(ctx, state)? != StreamKind::StringOutput {
        return Err(ObjectError::TypeError);
    }
    Ok(super::string_buffer::column(ctx, state)? == 0)
}

/// The result of looking for the next unit of input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Peeked {
    Unit(Word),
    Eof,
    /// The stream cannot report input without consuming it.
    Unavailable,
}

fn read_utf8(
    mut next: impl FnMut() -> Result<Option<u8>, ObjectError>,
) -> Result<Option<char>, ObjectError> {
    let Some(first) = next()? else {
        return Ok(None);
    };
    let width = match first {
        0x00..=0x7f => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return Err(ObjectError::Layout),
    };
    let mut bytes = [0_u8; 4];
    bytes[0] = first;
    for byte in bytes.iter_mut().take(width).skip(1) {
        *byte = next()?.ok_or(ObjectError::Layout)?;
    }
    let text = std::str::from_utf8(&bytes[..width]).map_err(|_| ObjectError::Layout)?;
    Ok(text.chars().next())
}

fn stdin_octet(ctx: &mut ThreadContext, state: Word) -> Result<Option<u8>, ObjectError> {
    let pending = simple_vector_ref(ctx, state, 2)?;
    if pending != Word::NIL {
        let character = pending
            .as_character()
            .and_then(char::from_u32)
            .ok_or(ObjectError::Layout)?;
        let offset = position(ctx, state, 3)?;
        let mut bytes = [0_u8; 4];
        let encoded = character.encode_utf8(&mut bytes).as_bytes();
        let byte = *encoded.get(offset).ok_or(ObjectError::Layout)?;
        if offset + 1 == encoded.len() {
            simple_vector_set(ctx, state, 2, Word::NIL)?;
            set_position(ctx, state, 3, 0)?;
        } else {
            set_position(ctx, state, 3, offset + 1)?;
        }
        let pos = position(ctx, state, POSITION)?;
        set_position(ctx, state, POSITION, pos.saturating_add(1))?;
        return Ok(Some(byte));
    }
    let mut byte = [0_u8; 1];
    let count =
        std::io::Read::read(&mut std::io::stdin(), &mut byte).map_err(|_| ObjectError::Layout)?;
    if count == 0 {
        return Ok(None);
    }
    let pos = position(ctx, state, POSITION)?;
    set_position(ctx, state, POSITION, pos.saturating_add(1))?;
    Ok(Some(byte[0]))
}

fn leaf_character(ctx: &mut ThreadContext, stream: Stream) -> Result<Option<char>, ObjectError> {
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    match state_kind(ctx, state)? {
        StreamKind::StringInput => {
            let pos = position(ctx, state, POSITION)?;
            let string = simple_vector_ref(ctx, state, 2)?;
            let length = string_length(ctx, string)?;
            let end = if simple_vector_length(ctx, state)? > 3 {
                position(ctx, state, 3)?
            } else {
                length
            };
            if pos >= end || pos >= length {
                return Ok(None);
            }
            let character = string_ref(ctx, string, pos)?;
            set_position(ctx, state, POSITION, pos.saturating_add(1))?;
            Ok(Some(character))
        }
        StreamKind::StandardInput | StreamKind::StandardTwoWay => {
            read_utf8(|| stdin_octet(ctx, state))
        }
        StreamKind::FileInput | StreamKind::FileIo => read_utf8(|| {
            Ok(crate::file::take_octets(ctx, state, 1)?.and_then(|octets| octets.first().copied()))
        }),
        StreamKind::Data => {
            let pos = position(ctx, state, POSITION)?;
            let length = simple_vector_length(ctx, state)?.saturating_sub(DATA);
            if pos >= length {
                return Ok(None);
            }
            let code = simple_vector_ref(ctx, state, DATA + pos)?
                .as_fixnum()
                .and_then(|code| u32::try_from(code).ok())
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)?;
            set_position(ctx, state, POSITION, pos.saturating_add(1))?;
            Ok(Some(code))
        }
        StreamKind::FileOutput
        | StreamKind::StringOutput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::Closed
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => Err(ObjectError::TypeError),
    }
}

pub fn leaf_next(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    unit: Unit,
) -> Result<Peeked, ObjectError> {
    if unit == Unit::Byte {
        let state = stream_state(ctx, stream)?;
        let kind = state_kind(ctx, state)?;
        if kind == StreamKind::StringInput {
            return Err(ObjectError::TypeError);
        }
        if matches!(kind, StreamKind::StandardInput | StreamKind::StandardTwoWay) {
            ensure_open(ctx, state)?;
            let value = stdin_octet(ctx, state)?;
            return Ok(value.map_or(Peeked::Eof, |byte| {
                Peeked::Unit(Word::fixnum(i64::from(byte)))
            }));
        }
        if matches!(kind, StreamKind::FileInput | StreamKind::FileIo) {
            let value = crate::file::take_element(ctx, runtime, state)?;
            return Ok(value.map_or(Peeked::Eof, Peeked::Unit));
        }
    }
    Ok(
        leaf_character(ctx, stream)?.map_or(Peeked::Eof, |character| {
            Peeked::Unit(match unit {
                Unit::Character => Word::character(u32::from(character)),
                Unit::Byte => Word::fixnum(i64::from(u32::from(character))),
            })
        }),
    )
}

pub fn leaf_peek(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Peeked, ObjectError> {
    let state = stream_state(ctx, stream)?;
    let pos = position(ctx, state, POSITION)?;
    let result = leaf_next(ctx, runtime, stream, Unit::Character)?;
    if let Peeked::Unit(character) = result {
        match state_kind(ctx, state)? {
            StreamKind::StandardInput | StreamKind::StandardTwoWay => {
                leaf_unread(ctx, stream, character)?;
            }
            StreamKind::FileInput => {
                let character = character
                    .as_character()
                    .and_then(char::from_u32)
                    .ok_or(ObjectError::Layout)?;
                crate::file::unread_interactive(ctx, state, character)?;
            }
            _ => {}
        }
    }
    set_position(ctx, state, POSITION, pos)?;
    Ok(result)
}

pub fn leaf_peek_available(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Peeked, ObjectError> {
    let state = stream_state(ctx, stream)?;
    if matches!(state_kind(ctx, state)?, StreamKind::StandardInput | StreamKind::StandardTwoWay) {
        let pending = simple_vector_ref(ctx, state, 2)?;
        return if pending == Word::NIL || position(ctx, state, 3)? != 0 {
            Ok(Peeked::Unavailable)
        } else {
            Ok(Peeked::Unit(pending))
        };
    }
    leaf_peek(ctx, runtime, stream)
}

pub fn leaf_unread(
    ctx: &mut ThreadContext,
    stream: Stream,
    character: Word,
) -> Result<(), ObjectError> {
    let state = stream_state(ctx, stream)?;
    match state_kind(ctx, state)? {
        StreamKind::StandardInput | StreamKind::StandardTwoWay => {
            let width = character
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)?
                .len_utf8();
            let previous = position(ctx, state, POSITION)?
                .checked_sub(width)
                .ok_or(ObjectError::TypeError)?;
            if simple_vector_ref(ctx, state, 2)? != Word::NIL {
                return Err(ObjectError::TypeError);
            }
            simple_vector_set(ctx, state, 2, character)?;
            set_position(ctx, state, 3, 0)?;
            set_position(ctx, state, POSITION, previous)
        }
        StreamKind::FileInput | StreamKind::FileIo => {
            let character = character
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)?;
            let width = character.len_utf8();
            let pos = position(ctx, state, POSITION)?;
            let previous = pos.checked_sub(width).ok_or(ObjectError::TypeError)?;
            crate::file::unread_interactive(ctx, state, character)?;
            set_position(ctx, state, POSITION, previous)
        }
        StreamKind::StringInput | StreamKind::Data => {
            let pos = position(ctx, state, POSITION)?;
            let previous = pos.checked_sub(1).ok_or(ObjectError::TypeError)?;
            set_position(ctx, state, POSITION, previous)
        }
        StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::Closed
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => Err(ObjectError::TypeError),
    }
}

enum PeekMode {
    Next,
    NonWhitespace,
    Character(char),
}

fn classify_peek_type(ctx: &ThreadContext, value: Word) -> Result<PeekMode, ObjectError> {
    if value == Word::NIL {
        return Ok(PeekMode::Next);
    }
    if value == Word::TRUE {
        return Ok(PeekMode::NonWhitespace);
    }
    if let ObjectRef::Character(code) = classify_object(ctx, value) {
        return char::from_u32(code)
            .map(PeekMode::Character)
            .ok_or(ObjectError::TypeError);
    }
    Err(ObjectError::TypeError)
}

/// The value of `*READTABLE*`, or `NIL` when the variable has no value.
fn peek_readtable(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let value = crate::standard::variable_value(ctx, runtime, "*READTABLE*")?;
    if value.is_unbound() {
        return Ok(Word::NIL);
    }
    if matches!(classify_object(ctx, value), ObjectRef::Readtable(_)) {
        return Ok(value);
    }
    Err(type_error(ctx, value, ObjectType::Readtable))
}

/// Whether `character` is whitespace in `readtable`, or in standard syntax when `readtable` is
/// `NIL`.
fn is_peek_whitespace(
    ctx: &ThreadContext,
    readtable: Word,
    character: char,
) -> Result<bool, ObjectError> {
    if readtable == Word::NIL {
        return Ok(matches!(character, ' ' | '\t' | '\n' | '\x0c' | '\r'));
    }
    has_whitespace_syntax(ctx, Readtable::from_word(readtable), character)
}

fn peek_until(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    peek_type: Word,
) -> Result<Option<Word>, ObjectError> {
    let mode = classify_peek_type(ctx, peek_type)?;
    let mut word = stream.into();
    with_root(ctx, &mut word, |ctx, word| {
        let mut readtable = match mode {
            PeekMode::NonWhitespace => peek_readtable(ctx, runtime)?,
            PeekMode::Next | PeekMode::Character(_) => Word::NIL,
        };
        with_root(ctx, &mut readtable, |ctx, readtable| {
            loop {
                let value = match peek_unit(ctx, runtime, Stream::from_word(*word))? {
                    Peeked::Unit(value) => value,
                    Peeked::Eof => return Ok(None),
                    Peeked::Unavailable => return Err(ObjectError::TypeError),
                };
                let character = value
                    .as_character()
                    .and_then(char::from_u32)
                    .ok_or(ObjectError::Layout)?;
                let matches = match mode {
                    PeekMode::Next => true,
                    PeekMode::NonWhitespace => !is_peek_whitespace(ctx, *readtable, character)?,
                    PeekMode::Character(target) => character == target,
                };
                if matches {
                    return Ok(Some(value));
                }
                next_unit(ctx, runtime, Stream::from_word(*word), Unit::Character)?;
            }
        })
    })
}

/// Apply `eof-error-p` and `eof-value`, read after input so that collection cannot stale them.
fn eof_from_args(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    first: usize,
    stream: Word,
) -> Result<Word, ObjectError> {
    if args.get(first).unwrap_or(Word::TRUE) == Word::NIL {
        return Ok(args.get(first + 1).unwrap_or(Word::NIL));
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::EndOfFile {
        stream,
    }));
    Err(ObjectError::TypeError)
}

/// Run `read` with `stream` rooted, so that an end of file reports the stream where
/// a collection during the read left it.
fn read_or_eof(
    ctx: &mut ThreadContext,
    args: &BuiltinArgs<'_>,
    first: usize,
    stream: Stream,
    read: impl FnOnce(&mut ThreadContext, Stream) -> Result<Option<Word>, ObjectError>,
) -> Result<Word, ObjectError> {
    let mut word = stream.into();
    with_root(ctx, &mut word, |ctx, word| {
        read(ctx, Stream::from_word(*word))?
            .map_or_else(|| eof_from_args(ctx, args, first, *word), Ok)
    })
}

pub fn read_char_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    read_or_eof(ctx, args, 1, stream, |ctx, stream| {
        next_unit(ctx, runtime, stream, Unit::Character)
    })
}

pub fn read_char_no_hang_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    let leaf = resolve(ctx, stream)?;
    if !is_gray(ctx, leaf) {
        return read_char_adapter(ctx, runtime, args, values);
    }
    let mut word = stream.into();
    with_root(ctx, &mut word, |ctx, word| {
        let value = call_gray(ctx, runtime, "STREAM-READ-CHAR-NO-HANG", &[leaf.into()])?;
        match gray_input(ctx, value) {
            Peeked::Eof => eof_from_args(ctx, args, 1, *word),
            Peeked::Unit(value) => Ok(value),
            Peeked::Unavailable => Ok(Word::NIL),
        }
    })
}

pub fn unread_char_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-INPUT*")?;
    let character = args.required(0)?;
    unread(ctx, runtime, stream, character)?;
    Ok(Word::NIL)
}

pub fn peek_char_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let peek_type_value = args.get(0).unwrap_or(Word::NIL);
    let stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-INPUT*")?;
    read_or_eof(ctx, args, 2, stream, |ctx, stream| {
        peek_until(ctx, runtime, stream, peek_type_value)
    })
}

pub fn read_line_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    let leaf = resolve(ctx, stream)?;
    let mut word = stream.into();
    if is_gray(ctx, leaf) {
        return with_root(ctx, &mut word, |ctx, word| {
            let arguments = [leaf.into()];
            let line = call_gray_values(ctx, runtime, "STREAM-READ-LINE", &arguments, values)?;
            let missing = values.as_slice().get(1).copied().unwrap_or(Word::NIL);
            if missing != Word::NIL && string_length(ctx, line)? == 0 {
                let value = eof_from_args(ctx, args, 1, *word)?;
                values.set(&[value, Word::TRUE]);
                return Ok(value);
            }
            values.set(&[line, missing]);
            Ok(line)
        });
    }
    let mut characters = Vec::new();
    let mut ended = false;
    let current = with_root(ctx, &mut word, |ctx, word| {
        while let Some(value) = next_unit(ctx, runtime, Stream::from_word(*word), Unit::Character)?
        {
            let character = value
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)?;
            if character == '\n' {
                ended = true;
                break;
            }
            characters.push(character);
        }
        Ok(*word)
    })?;
    if characters.is_empty() && !ended {
        let value = eof_from_args(ctx, args, 1, current)?;
        values.set(&[value, Word::TRUE]);
        return Ok(value);
    }
    let line = make_string(ctx, runtime, &characters)?;
    values.set(&[line, if ended { Word::NIL } else { Word::TRUE }]);
    Ok(line)
}

pub fn read_byte_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, 0)?;
    read_or_eof(ctx, args, 1, stream, |ctx, stream| {
        next_unit(ctx, runtime, stream, Unit::Byte)
    })
}
