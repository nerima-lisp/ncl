use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Package, Peeked, Runtime, Stream,
    StreamKind, ThreadContext, Word, car, cdr, classify_object, leaf_next, leaf_peek, leaf_unread,
    make_cons, make_simple_vector, make_stream, simple_vector_ref, simple_vector_set,
    stream_or_default, stream_state, write_byte_to_leaf, write_character_to_leaf,
};
use crate::file::stream_direction_matches;
use ncl_object::{symbol_value, with_root, with_roots};
use ncl_streams::{stream_element_type, stream_external_format};

const SYNONYM_DEPTH_LIMIT: usize = 1024;

/// What one input or output operation transfers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Character,
    Byte,
}

pub fn kind_of(ctx: &ThreadContext, stream: Stream) -> Result<StreamKind, ObjectError> {
    super::state_kind(ctx, stream_state(ctx, stream)?)
}

fn slot(ctx: &ThreadContext, stream: Stream, index: usize) -> Result<Word, ObjectError> {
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

fn component(ctx: &ThreadContext, stream: Stream, index: usize) -> Result<Stream, ObjectError> {
    Ok(Stream::from_word(slot(ctx, stream, index)?))
}

fn require_stream(ctx: &ThreadContext, word: Word) -> Result<Stream, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Stream(_) => Ok(Stream::from_word(word)),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject non-streams
    }
}

/// Follow synonym streams to the stream that currently performs the operation.
pub fn resolve(ctx: &ThreadContext, stream: Stream) -> Result<Stream, ObjectError> {
    let mut current = stream;
    for _ in 0..SYNONYM_DEPTH_LIMIT {
        if kind_of(ctx, current)? != StreamKind::Synonym {
            return Ok(current);
        }
        let value = symbol_value(ctx, slot(ctx, current, 1)?)?;
        current = require_stream(ctx, value)?;
    }
    Err(ObjectError::TypeError)
}

pub type Sink<'a> = dyn FnMut(&mut ThreadContext, &Runtime, Stream) -> Result<(), ObjectError> + 'a;

/// Apply `sink` to every non-composite stream that receives output written to `stream`.
pub fn each_sink(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    sink: &mut Sink<'_>,
) -> Result<(), ObjectError> {
    let stream = resolve(ctx, stream)?;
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
        write_character_to_leaf(ctx, runtime, leaf, character)
    })
}

pub fn write_byte_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    byte: u8,
) -> Result<(), ObjectError> {
    each_sink(ctx, runtime, stream, &mut |ctx, _, leaf| {
        write_byte_to_leaf(ctx, leaf, byte)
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
    let byte = value
        .as_fixnum()
        .and_then(|byte| u8::try_from(byte).ok())
        .ok_or(ObjectError::Layout)?;
    write_byte_to_stream(ctx, runtime, output, byte)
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
                let Peeked::Unit(value) = result else {
                    return Ok(result);
                };
                let stream = Stream::from_word(*word);
                let unread = slot(ctx, stream, 3)?
                    .as_fixnum()
                    .ok_or(ObjectError::Layout)?;
                if unread > 0 {
                    set_slot(ctx, stream, 3, Word::fixnum(unread - 1))?;
                } else {
                    echo(ctx, runtime, stream, value)?;
                }
                Ok(result)
            })
        }
        StreamKind::Concatenated => {
            first_available(ctx, stream, &mut |ctx, head| take(ctx, runtime, head, unit))
        }
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => leaf_next(ctx, stream, unit),
    }
}

/// Consume the next character or byte, returning `None` at end of file.
pub fn next_unit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    unit: Unit,
) -> Result<Option<Word>, ObjectError> {
    match take(ctx, runtime, stream, unit)? {
        Peeked::Unit(value) => Ok(Some(value)),
        Peeked::Eof => Ok(None),
        Peeked::Unavailable => Err(ObjectError::TypeError),
    }
}

/// Inspect the next character without consuming or echoing it.
pub fn peek_unit(ctx: &mut ThreadContext, stream: Stream) -> Result<Peeked, ObjectError> {
    let stream = resolve(ctx, stream)?;
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay | StreamKind::Echo => {
            let input = component(ctx, stream, 1)?;
            peek_unit(ctx, input)
        }
        StreamKind::Concatenated => first_available(ctx, stream, &mut peek_unit),
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => leaf_peek(ctx, stream),
    }
}

pub fn unread(ctx: &mut ThreadContext, stream: Stream) -> Result<(), ObjectError> {
    let stream = resolve(ctx, stream)?;
    super::ensure_open(ctx, stream_state(ctx, stream)?)?;
    match kind_of(ctx, stream)? {
        StreamKind::TwoWay => {
            let input = component(ctx, stream, 1)?;
            unread(ctx, input)
        }
        StreamKind::Echo => {
            let input = component(ctx, stream, 1)?;
            unread(ctx, input)?;
            let count = slot(ctx, stream, 3)?
                .as_fixnum()
                .ok_or(ObjectError::Layout)?;
            set_slot(ctx, stream, 3, Word::fixnum(count.saturating_add(1)))
        }
        StreamKind::Concatenated => {
            let list = slot(ctx, stream, 1)?;
            let head = Stream::from_word(car(ctx, list)?);
            unread(ctx, head)
        }
        StreamKind::Broadcast | StreamKind::Synonym => Err(ObjectError::TypeError),
        StreamKind::Data
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay => leaf_unread(ctx, stream),
    }
}

/// The stream that answers attribute queries for `stream`, or `None` for an empty broadcast.
pub fn attribute_source(
    ctx: &ThreadContext,
    stream: Stream,
) -> Result<Option<Stream>, ObjectError> {
    let stream = resolve(ctx, stream)?;
    if kind_of(ctx, stream)? != StreamKind::Broadcast {
        return Ok(Some(stream));
    }
    let mut list = slot(ctx, stream, 1)?;
    let mut last = None;
    while list != Word::NIL {
        last = Some(Stream::from_word(car(ctx, list)?));
        list = cdr(ctx, list)?;
    }
    last.map_or(Ok(None), |last| attribute_source(ctx, last))
}

fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

/// Allocate a composite stream whose state is `[kind, fields...]`.
fn make_composite(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    kind: StreamKind,
    direction: Option<&str>,
    fields: &[Word],
) -> Result<Word, ObjectError> {
    with_roots(ctx, fields, |ctx, fields| {
        let mut direction = match direction {
            Some(name) => common_lisp_symbol(ctx, runtime, name)?,
            None => Word::NIL,
        };
        with_root(ctx, &mut direction, |ctx, direction| {
            let mut values = vec![Word::fixnum(kind.code())];
            values.extend(fields.iter().map(|field| **field));
            let state = make_simple_vector(ctx, runtime, &values)?;
            Ok(make_stream(
                ctx,
                runtime,
                *direction,
                Word::NIL,
                Word::NIL,
                state,
                Word::NIL,
            )?
            .into())
        })
    })
}

fn require_direction(ctx: &ThreadContext, word: Word, direction: &str) -> Result<(), ObjectError> {
    require_stream(ctx, word)?;
    if stream_direction_matches(ctx, word, direction)? {
        Ok(())
    } else {
        Err(ObjectError::TypeError)
    }
}

fn argument_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    direction: &str,
) -> Result<Word, ObjectError> {
    let mut words = Vec::with_capacity(args.len());
    for index in 0..args.len() {
        let word = args.required(index)?;
        require_direction(ctx, word, direction)?;
        words.push(word);
    }
    with_roots(ctx, &words, |ctx, words| {
        let mut list = Word::NIL;
        for word in words.iter().rev() {
            list = with_root(ctx, &mut list, |ctx, list| {
                make_cons(ctx, runtime, **word, *list)
            })?;
        }
        Ok(list)
    })
}

pub fn make_broadcast_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let list = argument_list(ctx, runtime, args, "OUTPUT")?;
    make_composite(ctx, runtime, StreamKind::Broadcast, Some("OUTPUT"), &[list])
}

pub fn make_concatenated_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let list = argument_list(ctx, runtime, args, "INPUT")?;
    make_composite(ctx, runtime, StreamKind::Concatenated, None, &[list])
}

fn input_and_output(
    ctx: &ThreadContext,
    args: &BuiltinArgs<'_>,
) -> Result<(Word, Word), ObjectError> {
    let input = args.required(0)?;
    let output = args.required(1)?;
    require_direction(ctx, input, "INPUT")?;
    require_direction(ctx, output, "OUTPUT")?;
    Ok((input, output))
}

pub fn make_two_way_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (input, output) = input_and_output(ctx, args)?;
    make_composite(
        ctx,
        runtime,
        StreamKind::TwoWay,
        Some("IO"),
        &[input, output],
    )
}

pub fn make_echo_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (input, output) = input_and_output(ctx, args)?;
    make_composite(
        ctx,
        runtime,
        StreamKind::Echo,
        Some("IO"),
        &[input, output, Word::fixnum(0)],
    )
}

pub fn make_synonym_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = args.required(0)?;
    if !matches!(classify_object(ctx, symbol), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    make_composite(ctx, runtime, StreamKind::Synonym, None, &[symbol])
}

fn composite_field(
    ctx: &ThreadContext,
    args: &BuiltinArgs<'_>,
    expected: StreamKind,
    index: usize,
) -> Result<Word, ObjectError> {
    let stream = require_stream(ctx, args.required(0)?)?;
    if kind_of(ctx, stream)? != expected {
        return Err(ObjectError::TypeError);
    }
    slot(ctx, stream, index)
}

macro_rules! composite_accessor {
    ($name:ident, $kind:ident, $index:literal) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            _runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            composite_field(ctx, args, StreamKind::$kind, $index)
        }
    };
}
composite_accessor!(broadcast_streams_adapter, Broadcast, 1);
composite_accessor!(concatenated_streams_adapter, Concatenated, 1);
composite_accessor!(two_way_input_adapter, TwoWay, 1);
composite_accessor!(two_way_output_adapter, TwoWay, 2);
composite_accessor!(echo_input_adapter, Echo, 1);
composite_accessor!(echo_output_adapter, Echo, 2);
composite_accessor!(synonym_symbol_adapter, Synonym, 1);

/// `LISTEN`: true when a character can be taken without blocking.
pub fn listen_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    Ok(match peek_unit(ctx, stream)? {
        Peeked::Unit(_) => Word::TRUE,
        Peeked::Eof | Peeked::Unavailable => Word::NIL,
    })
}

/// `CLEAR-INPUT`: no stream here buffers interactive input, so only the designator is checked.
pub fn clear_input_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    kind_of(ctx, require_stream(ctx, stream.into())?)?;
    Ok(Word::NIL)
}

/// `CLEAR-OUTPUT`: output is not buffered by these streams, so only the designator is checked.
pub fn clear_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    kind_of(ctx, require_stream(ctx, stream.into())?)?;
    Ok(Word::NIL)
}

pub fn element_type_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Word, ObjectError> {
    let Some(source) = attribute_source(ctx, stream)? else {
        return Ok(Word::TRUE);
    };
    match kind_of(ctx, source)? {
        StreamKind::TwoWay | StreamKind::Echo => {
            let input = component(ctx, source, 1)?;
            element_type_of(ctx, runtime, input)
        }
        StreamKind::Concatenated => {
            let list = slot(ctx, source, 1)?;
            if list == Word::NIL {
                common_lisp_symbol(ctx, runtime, "CHARACTER")
            } else {
                let head = Stream::from_word(car(ctx, list)?);
                element_type_of(ctx, runtime, head)
            }
        }
        StreamKind::Data
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::FileOutput
        | StreamKind::FileIo
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay
        | StreamKind::Broadcast
        | StreamKind::Synonym => stream_element_type(ctx, source),
    }
}

pub fn external_format_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Word, ObjectError> {
    if let Some(source) = attribute_source(ctx, stream)? {
        return stream_external_format(ctx, source);
    }
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    Ok(Package::from_word(package)
        .intern(ctx, runtime, "DEFAULT")?
        .0)
}
