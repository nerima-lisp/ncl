use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Peeked, Runtime, StreamKind,
    ThreadContext, Word, call_gray, classify_object, common_lisp_symbol, each_sink, input_leaf,
    is_gray, kind_of, make_cons, make_simple_vector, make_stream, resolve, slot, stream_from_args,
    stream_or_default,
};
use crate::file::stream_direction_matches;
use crate::type_error::{direction_error, named_type_error, type_error};
use ncl_object::{ObjectType, with_root, with_roots};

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

fn require_direction(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
    direction: &str,
) -> Result<(), ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, index)?;
    if stream_direction_matches(ctx, runtime, stream.into(), direction)? {
        return Ok(());
    }
    let predicate = if direction == "INPUT" {
        "INPUT-STREAM-P"
    } else {
        "OUTPUT-STREAM-P"
    };
    let datum = args.required(index)?;
    Err(direction_error(ctx, runtime, datum, predicate))
}

fn argument_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    direction: &str,
) -> Result<Word, ObjectError> {
    // Checking a Gray stream calls Lisp, so arguments are copied only after every check.
    for index in 0..args.len() {
        require_direction(ctx, runtime, args, index, direction)?;
    }
    let mut words = Vec::with_capacity(args.len());
    for index in 0..args.len() {
        words.push(args.required(index)?);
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
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<[Word; 2], ObjectError> {
    require_direction(ctx, runtime, args, 0, "INPUT")?;
    require_direction(ctx, runtime, args, 1, "OUTPUT")?;
    Ok([args.required(0)?, args.required(1)?])
}

pub fn make_two_way_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let fields = input_and_output(ctx, runtime, args)?;
    make_composite(ctx, runtime, StreamKind::TwoWay, Some("IO"), &fields)
}

pub fn make_echo_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [input, output] = input_and_output(ctx, runtime, args)?;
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
        return Err(type_error(ctx, symbol, ObjectType::Symbol));
    }
    make_composite(ctx, runtime, StreamKind::Synonym, None, &[symbol])
}

fn composite_field(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    (expected, name): (StreamKind, &str),
    index: usize,
) -> Result<Word, ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, 0)?;
    if is_gray(ctx, stream) || kind_of(ctx, stream)? != expected {
        return Err(named_type_error(ctx, runtime, stream.into(), name));
    }
    slot(ctx, stream, index)
}

macro_rules! composite_accessor {
    ($name:ident, $kind:ident, $class:literal, $index:literal) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            composite_field(ctx, runtime, args, (StreamKind::$kind, $class), $index)
        }
    };
}
composite_accessor!(broadcast_streams_adapter, Broadcast, "BROADCAST-STREAM", 1);
composite_accessor!(
    concatenated_streams_adapter,
    Concatenated,
    "CONCATENATED-STREAM",
    1
);
composite_accessor!(two_way_input_adapter, TwoWay, "TWO-WAY-STREAM", 1);
composite_accessor!(two_way_output_adapter, TwoWay, "TWO-WAY-STREAM", 2);
composite_accessor!(echo_input_adapter, Echo, "ECHO-STREAM", 1);
composite_accessor!(echo_output_adapter, Echo, "ECHO-STREAM", 2);
composite_accessor!(synonym_symbol_adapter, Synonym, "SYNONYM-STREAM", 1);

/// `LISTEN`: true when a character can be taken without blocking.
pub fn listen_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    let leaf = input_leaf(ctx, stream)?;
    if is_gray(ctx, leaf) {
        let ready = call_gray(ctx, runtime, "STREAM-LISTEN", &[leaf.into()])? != Word::NIL;
        return Ok(if ready { Word::TRUE } else { Word::NIL });
    }
    Ok(match super::peek_available(ctx, runtime, stream)? {
        Peeked::Unit(_) => Word::TRUE,
        Peeked::Eof | Peeked::Unavailable => Word::NIL,
    })
}

/// `CLEAR-INPUT`: discard any buffered standard-input character.
pub fn clear_input_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-INPUT*")?;
    let leaf = input_leaf(ctx, stream)?;
    if is_gray(ctx, leaf) {
        call_gray(ctx, runtime, "STREAM-CLEAR-INPUT", &[leaf.into()])?;
    } else if matches!(
        kind_of(ctx, leaf)?,
        StreamKind::StandardInput | StreamKind::StandardTwoWay
    ) {
        let state = super::stream_state(ctx, leaf)?;
        let pending = super::simple_vector_ref(ctx, state, 2)?;
        if pending != Word::NIL {
            let character = pending
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::Layout)?;
            let remaining = character
                .len_utf8()
                .checked_sub(super::position(ctx, state, 3)?)
                .ok_or(ObjectError::Layout)?;
            let current = super::position(ctx, state, super::POSITION)?;
            super::set_position(
                ctx,
                state,
                super::POSITION,
                current.saturating_add(remaining),
            )?;
        }
        super::simple_vector_set(ctx, state, 2, Word::NIL)?;
        super::set_position(ctx, state, 3, 0)?;
    }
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
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) || kind_of(ctx, stream)? != StreamKind::Closed {
        each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
            if is_gray(ctx, leaf) {
                call_gray(ctx, runtime, "STREAM-CLEAR-OUTPUT", &[leaf.into()])?;
            }
            Ok(())
        })?;
    }
    Ok(Word::NIL)
}
