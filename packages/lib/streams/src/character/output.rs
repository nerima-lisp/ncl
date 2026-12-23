use super::pass_arguments;
use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, Stream, StreamKind,
    ThreadContext, Word, call_gray, classify_object, each_sink, ensure_open, is_gray, make_cons,
    pop_root, position, push_root, resolve, set_position, simple_vector_length, simple_vector_ref,
    simple_vector_set, state_kind, stream_or_default, stream_state, write_byte_to_stream,
    write_to_stream,
};
use crate::{DATA, POSITION};
use ncl_object::FunctionObject;

pub fn write_character_to_leaf(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    character: char,
) -> Result<(), ObjectError> {
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    let kind = state_kind(ctx, state)?;
    match kind {
        StreamKind::FileOutput | StreamKind::FileIo => {
            let mut buffer = [0; 4];
            let encoded = character.encode_utf8(&mut buffer);
            crate::file::write_bytes(ctx, state, encoded.as_bytes())?;
        }
        StreamKind::StandardOutput | StreamKind::StandardTwoWay => {
            let mut output = std::io::stdout();
            let mut buffer = [0; 4];
            let encoded = character.encode_utf8(&mut buffer);
            std::io::Write::write_all(&mut output, encoded.as_bytes())
                .map_err(|_| ObjectError::Layout)?;
        }
        StreamKind::StandardError => {
            let mut output = std::io::stderr();
            let mut buffer = [0; 4];
            let encoded = character.encode_utf8(&mut buffer);
            std::io::Write::write_all(&mut output, encoded.as_bytes())
                .map_err(|_| ObjectError::Layout)?;
        }
        StreamKind::StandardInput
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => return Err(ObjectError::TypeError),
        StreamKind::StringOutput => {
            let mut state = state;
            let token = push_root(ctx, &mut state);
            let result = (|| {
                let count = position(ctx, state, 1)?;
                let list = simple_vector_ref(ctx, state, 2)?;
                let next = make_cons(ctx, runtime, Word::character(u32::from(character)), list)?;
                simple_vector_set(ctx, state, 2, next)?;
                set_position(ctx, state, 1, count.saturating_add(1))
            })();
            if !pop_root(ctx, token) {
                return Err(ObjectError::Layout);
            }
            result?;
        }
        StreamKind::StringInput | StreamKind::Data | StreamKind::FileInput | StreamKind::Closed => {
            if kind != StreamKind::Data {
                return Err(ObjectError::TypeError);
            }
            let pos = position(ctx, state, POSITION)?;
            if DATA + pos >= simple_vector_length(ctx, state)? {
                return Err(ObjectError::TypeError);
            }
            simple_vector_set(
                ctx,
                state,
                DATA + pos,
                Word::fixnum(i64::from(u32::from(character))),
            )?;
            set_position(ctx, state, POSITION, pos.saturating_add(1))?;
        }
    }
    Ok(())
}

pub fn write_char_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let character = if let ObjectRef::Character(code) = classify_object(ctx, args.required(0)?) {
        char::from_u32(code).ok_or(ObjectError::TypeError)?
    } else {
        return Err(ObjectError::TypeError);
    };
    let stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?;
    write_to_stream(ctx, runtime, stream, character)?;
    args.required(0)
}

pub fn write_byte_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?;
    let leaf = resolve(ctx, stream)?;
    if is_gray(ctx, leaf) {
        let arguments = [leaf.into(), args.required(0)?];
        call_gray(ctx, runtime, "STREAM-WRITE-BYTE", &arguments)?;
        return args.required(0);
    }
    let byte = args
        .required(0)?
        .as_fixnum()
        .and_then(|byte| u8::try_from(byte).ok())
        .ok_or(ObjectError::TypeError)?;
    write_byte_to_stream(ctx, runtime, stream, byte)?;
    args.required(0)
}

pub fn write_byte_to_leaf(
    ctx: &mut ThreadContext,
    stream: Stream,
    byte: u8,
) -> Result<(), ObjectError> {
    let state = stream_state(ctx, stream)?;
    ensure_open(ctx, state)?;
    match state_kind(ctx, state)? {
        StreamKind::FileOutput | StreamKind::FileIo => {
            crate::file::write_bytes(ctx, state, &[byte])?;
        }
        StreamKind::StandardOutput | StreamKind::StandardTwoWay => {
            std::io::Write::write_all(&mut std::io::stdout(), &[byte])
                .map_err(|_| ObjectError::Layout)?;
        }
        StreamKind::StandardError => {
            std::io::Write::write_all(&mut std::io::stderr(), &[byte])
                .map_err(|_| ObjectError::Layout)?;
        }
        StreamKind::StandardInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::Data
        | StreamKind::FileInput
        | StreamKind::Closed
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => return Err(ObjectError::TypeError),
    }
    Ok(())
}

pub fn finish_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    flush_output(ctx, runtime, args, "STREAM-FINISH-OUTPUT")
}

pub fn force_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    flush_output(ctx, runtime, args, "STREAM-FORCE-OUTPUT")
}

fn flush_output(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    generic: &str,
) -> Result<Word, ObjectError> {
    let stream = stream_or_default(ctx, runtime, args, 0, "*STANDARD-OUTPUT*")?;
    each_sink(ctx, runtime, stream, &mut |ctx, runtime, leaf| {
        if is_gray(ctx, leaf) {
            return call_gray(ctx, runtime, generic, &[leaf.into()]).map(|_| ());
        }
        finish_leaf(ctx, leaf)
    })?;
    Ok(Word::NIL)
}

fn finish_leaf(ctx: &ThreadContext, stream: Stream) -> Result<(), ObjectError> {
    let state = stream_state(ctx, stream)?;
    match state_kind(ctx, state)? {
        StreamKind::FileOutput | StreamKind::FileIo => crate::file::flush_file_stream(ctx, state),
        StreamKind::StandardOutput | StreamKind::StandardTwoWay => {
            std::io::Write::flush(&mut std::io::stdout()).map_err(|_| ObjectError::Layout)
        }
        StreamKind::StandardError => {
            std::io::Write::flush(&mut std::io::stderr()).map_err(|_| ObjectError::Layout)
        }
        StreamKind::StandardInput
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::Data
        | StreamKind::FileInput => Ok(()),
        StreamKind::Closed
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => Err(ObjectError::TypeError),
    }
}

/// `WRITE`. The printer owns object output and its keyword arguments, and
/// registers it as `NCL-EXT::%WRITE`, which this function calls with its own
/// arguments.
pub fn write_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let words = pass_arguments(args)?;
    let printer = runtime
        .function(ctx, "NCL-EXT", "%WRITE")
        .ok_or(ObjectError::UndefinedFunction)?;
    let printer = FunctionObject::try_from(printer).map_err(|_| ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, printer, &words)
}
