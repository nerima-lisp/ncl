use super::{
    ObjectError, ObjectRef, Peeked, Runtime, Stream, StreamKind, ThreadContext, Word, call_gray,
    car, cdr, classify_object, ensure_open, gray_input, is_gray, leaf_next, leaf_peek,
    leaf_peek_available, leaf_unread, require_finite, simple_vector_ref, simple_vector_set,
    stream_state, write_byte_to_leaf, write_character_to_leaf,
};
use crate::file::write_bytes;
use ncl_object::{string_ref, symbol_value, with_root};

pub const SYNONYM_DEPTH_LIMIT: usize = 1024;

/// What one input or output operation transfers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Character,
    Byte,
}

pub fn kind_of(ctx: &ThreadContext, stream: Stream) -> Result<StreamKind, ObjectError> {
    super::state_kind(ctx, stream_state(ctx, stream)?)
}

pub fn slot(ctx: &ThreadContext, stream: Stream, index: usize) -> Result<Word, ObjectError> {
    simple_vector_ref(ctx, stream_state(ctx, stream)?, index)
}

fn set_slot(
    ctx: &mut ThreadContext,
    stream: Stream,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    let state = stream_state(ctx, stream)?;
    simple_vector_set(ctx, state, index, value)
}

pub fn component(ctx: &ThreadContext, stream: Stream, index: usize) -> Result<Stream, ObjectError> {
    Ok(Stream::from_word(slot(ctx, stream, index)?))
}

fn require_stream(ctx: &ThreadContext, word: Word) -> Result<Stream, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Stream(_) | ObjectRef::Instance(_) => Ok(Stream::from_word(word)),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject non-streams
    }
}

/// Follow synonym streams to the stream that currently performs the operation.
pub fn resolve(ctx: &ThreadContext, stream: Stream) -> Result<Stream, ObjectError> {
    let mut current = stream;
    for _ in 0..SYNONYM_DEPTH_LIMIT {
        if is_gray(ctx, current) || kind_of(ctx, current)? != StreamKind::Synonym {
            return Ok(current);
        }
        let value = symbol_value(ctx, slot(ctx, current, 1)?)?;
        current = require_stream(ctx, value)?;
    }
    Err(ObjectError::TypeError)
}

/// Follow synonym, two-way, and echo streams to the stream that supplies input.
pub fn input_leaf(ctx: &ThreadContext, stream: Stream) -> Result<Stream, ObjectError> {
    require_finite(ctx, stream, 0)?;
    let stream = resolve(ctx, stream)?;
    if !is_gray(ctx, stream)
        && matches!(kind_of(ctx, stream)?, StreamKind::TwoWay | StreamKind::Echo)
    {
        return input_leaf(ctx, component(ctx, stream, 1)?);
    }
    Ok(stream)
}

pub type Sink<'a> = dyn FnMut(&mut ThreadContext, &Runtime, Stream) -> Result<(), ObjectError> + 'a;

/// Apply `sink` to every non-composite stream that receives output written to `stream`.
pub fn each_sink(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    sink: &mut Sink<'_>,
) -> Result<(), ObjectError> {
    require_finite(ctx, stream, 0)?;
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) {
        return sink(ctx, runtime, stream);
    }
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay | StreamKind::Echo => {
            let output = component(ctx, stream, 2)?;
            each_sink(ctx, runtime, output, sink)
        }
        StreamKind::Broadcast => {
            let mut list = slot(ctx, stream, 1)?;
            while list != Word::NIL {
                with_root(ctx, &mut list, |ctx, list| {
                    let target = Stream::from_word(car(ctx, *list)?);
                    each_sink(ctx, runtime, target, sink)
                })?;
                list = cdr(ctx, list)?;
            }
            Ok(())
        }
        StreamKind::Concatenated | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::FileInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => sink(ctx, runtime, stream),
    }
}

pub fn write_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    character: char,
) -> Result<(), ObjectError> {
    each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
        if is_gray(ctx, leaf) {
            let arguments = [leaf.into(), Word::character(u32::from(character))];
            return call_gray(ctx, runtime, "STREAM-WRITE-CHAR", &arguments).map(|_| ());
        }
        write_character_to_leaf(ctx, runtime, leaf, character)
    })
}

/// Whether `stream` itself writes to a file. A malformed stream does not.
pub fn writes_file(ctx: &ThreadContext, stream: Stream) -> bool {
    matches!(
        kind_of(ctx, stream),
        Ok(StreamKind::FileOutput | StreamKind::FileIo)
    )
}

/// Write `octets` to a file stream, opening its file once, or not at all when there are none.
pub fn write_octets(
    ctx: &mut ThreadContext,
    stream: Stream,
    octets: &[u8],
) -> Result<(), ObjectError> {
    if octets.is_empty() {
        return Ok(());
    }
    stream_state(ctx, stream).and_then(|state| write_bytes(ctx, state, octets))
}

fn write_string_to_file(
    ctx: &mut ThreadContext,
    stream: Stream,
    string: Word,
    start: usize,
    end: usize,
) -> Result<(), ObjectError> {
    (start..end)
        .map(|index| string_ref(ctx, string, index))
        .collect::<Result<String, _>>()
        .and_then(|text| write_octets(ctx, stream, text.as_bytes()))
}

/// Write the characters `start..end` of `string` to every sink of `stream`.
pub fn write_string_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    mut string: Word,
    start: usize,
    end: usize,
) -> Result<(), ObjectError> {
    let bound = |index| {
        i64::try_from(index)
            .map(Word::fixnum)
            .map_err(|_| ObjectError::Layout)
    };
    let [first, last] = [bound(start)?, bound(end)?];
    with_root(ctx, &mut string, |ctx, string| {
        each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
            if is_gray(ctx, leaf) {
                let arguments = [leaf.into(), *string, first, last];
                return call_gray(ctx, runtime, "STREAM-WRITE-STRING", &arguments).map(|_| ());
            }
            if writes_file(ctx, leaf) {
                return write_string_to_file(ctx, leaf, *string, start, end);
            }
            if kind_of(ctx, leaf)? == StreamKind::StringOutput {
                let mut leaf = leaf.into();
                return with_root(ctx, &mut leaf, |ctx, leaf| {
                    let mut offset = start;
                    while offset < end {
                        let end_chunk = end.min(offset.saturating_add(65_536));
                        let words = ctx.read_object_words(
                            *string,
                            ncl_object::widetag::STRING,
                            ncl_object::string_offset::DATA + offset
                                ..ncl_object::string_offset::DATA + end_chunk,
                        )?;
                        let state = stream_state(ctx, Stream::from_word(*leaf))?;
                        ensure_open(ctx, state)?;
                        super::string_buffer::append(ctx, runtime, state, &words)?;
                        offset = end_chunk;
                    }
                    Ok(())
                });
            }
            let mut leaf = leaf.into();
            with_root(ctx, &mut leaf, |ctx, leaf| {
                for index in start..end {
                    let character = string_ref(ctx, *string, index)?;
                    let leaf = Stream::from_word(*leaf);
                    write_character_to_leaf(ctx, runtime, leaf, character)?;
                }
                Ok(())
            })
        })
    })
}

pub fn terpri_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<(), ObjectError> {
    each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
        if is_gray(ctx, leaf) {
            return call_gray(ctx, runtime, "STREAM-TERPRI", &[leaf.into()]).map(|_| ());
        }
        write_character_to_leaf(ctx, runtime, leaf, '\n')
    })
}

pub fn write_byte_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    mut value: Word,
) -> Result<(), ObjectError> {
    with_root(ctx, &mut value, |ctx, value| {
        each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
            if is_gray(ctx, leaf) {
                let arguments = [leaf.into(), *value];
                return call_gray(ctx, runtime, "STREAM-WRITE-BYTE", &arguments).map(|_| ());
            }
            write_byte_to_leaf(ctx, runtime, leaf, *value)
        })
    })
}

fn echo(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    value: Word,
) -> Result<(), ObjectError> {
    let output = component(ctx, stream, 2)?;
    if let Some(code) = value.as_character() {
        let character = char::from_u32(code).ok_or(ObjectError::Layout)?;
        return write_to_stream(ctx, runtime, output, character);
    }
    write_byte_to_stream(ctx, runtime, output, value)
}

/// Run `operation` on concatenated components, discarding each one that reports end of file.
fn first_available(
    ctx: &mut ThreadContext,
    stream: Stream,
    operation: &mut dyn FnMut(&mut ThreadContext, Stream) -> Result<Peeked, ObjectError>,
) -> Result<Peeked, ObjectError> {
    let mut word = stream.into();
    with_root(ctx, &mut word, |ctx, word| {
        loop {
            let list = slot(ctx, Stream::from_word(*word), 1)?;
            if list == Word::NIL {
                return Ok(Peeked::Eof);
            }
            let head = Stream::from_word(car(ctx, list)?);
            let result = operation(ctx, head)?;
            if !matches!(result, Peeked::Eof) {
                return Ok(result);
            }
            let list = slot(ctx, Stream::from_word(*word), 1)?;
            let rest = cdr(ctx, list)?;
            set_slot(ctx, Stream::from_word(*word), 1, rest)?;
        }
    })
}

fn take(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    unit: Unit,
) -> Result<Peeked, ObjectError> {
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) {
        let name = match unit {
            Unit::Character => "STREAM-READ-CHAR",
            Unit::Byte => "STREAM-READ-BYTE",
        };
        let value = call_gray(ctx, runtime, name, &[stream.into()])?;
        return Ok(gray_input(ctx, value));
    }
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay => {
            let input = component(ctx, stream, 1)?;
            take(ctx, runtime, input, unit)
        }
        StreamKind::Echo => {
            let mut word = stream.into();
            with_root(ctx, &mut word, |ctx, word| {
                let input = component(ctx, Stream::from_word(*word), 1)?;
                let result = take(ctx, runtime, input, unit)?;
                let Peeked::Unit(mut value) = result else {
                    return Ok(result);
                };
                let stream = Stream::from_word(*word);
                let unread = slot(ctx, stream, 3)?
                    .as_fixnum()
                    .ok_or(ObjectError::Layout)?;
                if unread > 0 {
                    set_slot(ctx, stream, 3, Word::fixnum(unread - 1))?;
                } else {
                    with_root(ctx, &mut value, |ctx, value| {
                        echo(ctx, runtime, stream, *value)
                    })?;
                }
                Ok(Peeked::Unit(value))
            })
        }
        StreamKind::Concatenated => {
            first_available(ctx, stream, &mut |ctx, head| take(ctx, runtime, head, unit))
        }
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::FileInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => leaf_next(ctx, runtime, stream, unit),
    }
}

/// Consume the next character or byte, returning `None` at end of file.
pub fn next_unit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    unit: Unit,
) -> Result<Option<Word>, ObjectError> {
    require_finite(ctx, stream, 0)?;
    match take(ctx, runtime, stream, unit)? {
        Peeked::Unit(value) => Ok(Some(value)),
        Peeked::Eof => Ok(None),
        Peeked::Unavailable => Err(ObjectError::TypeError),
    }
}

/// Inspect the next character without consuming or echoing it.
pub fn peek_unit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Peeked, ObjectError> {
    peek_impl(ctx, runtime, stream, true)
}

pub fn peek_available(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Peeked, ObjectError> {
    peek_impl(ctx, runtime, stream, false)
}

fn peek_impl(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    blocking: bool,
) -> Result<Peeked, ObjectError> {
    require_finite(ctx, stream, 0)?;
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) {
        let mut word = stream.into();
        return with_root(ctx, &mut word, |ctx, word| {
            if !blocking && call_gray(ctx, runtime, "STREAM-LISTEN", &[*word])? == Word::NIL {
                return Ok(Peeked::Unavailable);
            }
            let value = call_gray(ctx, runtime, "STREAM-PEEK-CHAR", &[*word])?;
            Ok(gray_input(ctx, value))
        });
    }
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay | StreamKind::Echo => {
            let input = component(ctx, stream, 1)?;
            peek_impl(ctx, runtime, input, blocking)
        }
        StreamKind::Concatenated => first_available(ctx, stream, &mut |ctx, head| {
            peek_impl(ctx, runtime, head, blocking)
        }),
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::FileInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => {
            if blocking {
                leaf_peek(ctx, runtime, stream)
            } else {
                leaf_peek_available(ctx, runtime, stream)
            }
        }
    }
}

pub fn unread(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    character: Word,
) -> Result<(), ObjectError> {
    require_finite(ctx, stream, 0)?;
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) {
        let arguments = [stream.into(), character];
        return call_gray(ctx, runtime, "STREAM-UNREAD-CHAR", &arguments).map(|_| ());
    }
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay => {
            let input = component(ctx, stream, 1)?;
            unread(ctx, runtime, input, character)
        }
        StreamKind::Echo => {
            let mut word = stream.into();
            with_root(ctx, &mut word, |ctx, word| {
                let input = component(ctx, Stream::from_word(*word), 1)?;
                unread(ctx, runtime, input, character)?;
                let stream = Stream::from_word(*word);
                let count = slot(ctx, stream, 3)?
                    .as_fixnum()
                    .ok_or(ObjectError::Layout)?;
                set_slot(ctx, stream, 3, Word::fixnum(count.saturating_add(1)))
            })
        }
        StreamKind::Concatenated => {
            let list = slot(ctx, stream, 1)?;
            let head = Stream::from_word(car(ctx, list)?);
            unread(ctx, runtime, head, character)
        }
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::FileInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => leaf_unread(ctx, stream, character),
    }
}
