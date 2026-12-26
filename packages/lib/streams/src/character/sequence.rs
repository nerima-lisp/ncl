use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, Stream, StreamKind,
    ThreadContext, Unit, Word, bounds, call_gray, car, cdr, classify_object, element_type_of,
    is_gray, kind_of, next_unit, resolve, simple_vector_length, simple_vector_ref,
    simple_vector_set, stream_from_args, stream_or_default, stream_state, string_length,
    string_ref, write_byte_to_stream, write_octets, write_string_to_stream, write_to_stream,
    writes_file,
};
use crate::file::{file_element, symbol_text};
use crate::type_error::type_error;
use ncl_object::{
    ObjectType, RootSlot, rplaca, specialized_array_ref, specialized_array_set, string_set,
    with_root, with_roots,
};

fn sequence_length(ctx: &mut ThreadContext, sequence: Word) -> Result<usize, ObjectError> {
    if sequence == Word::NIL {
        return Ok(0);
    }
    match classify_object(ctx, sequence) {
        ObjectRef::String(_) => string_length(ctx, sequence),
        ObjectRef::SimpleVector(_) => simple_vector_length(ctx, sequence),
        ObjectRef::SpecializedArray(_) => ncl_object::array_dimensions(ctx, sequence)?
            .first()
            .copied()
            .ok_or(ObjectError::Layout),
        ObjectRef::Array(_) => {
            let &[capacity] = ncl_arrays::array_dimensions(ctx, sequence)?.as_slice() else {
                return Err(type_error(ctx, sequence, ObjectType::Sequence));
            };
            if ncl_arrays::array_has_fill_pointer_p(ctx, sequence)? {
                ncl_arrays::fill_pointer(ctx, sequence)
            } else {
                Ok(capacity)
            }
        }
        ObjectRef::Cons(_) => {
            let mut length = 0_usize;
            let mut rest = sequence;
            while rest != Word::NIL {
                rest = cdr(ctx, rest)?;
                length = length.saturating_add(1);
            }
            Ok(length)
        }
        _ => Err(type_error(ctx, sequence, ObjectType::Sequence)), // check-added-lines: allow(wildcard) reject non-sequences
    }
}

fn nth_cons(ctx: &ThreadContext, list: Word, index: usize) -> Result<Word, ObjectError> {
    (0..index).try_fold(list, |rest, _| cdr(ctx, rest))
}

/// The cons at `start` for a list, which the transfer loops then follow one step at a time.
fn first_cons(ctx: &ThreadContext, sequence: Word, start: usize) -> Result<Word, ObjectError> {
    if matches!(classify_object(ctx, sequence), ObjectRef::Cons(_)) {
        nth_cons(ctx, sequence, start)
    } else {
        Ok(Word::NIL)
    }
}

fn element(
    ctx: &ThreadContext,
    sequence: Word,
    cursor: Word,
    index: usize,
) -> Result<Word, ObjectError> {
    match classify_object(ctx, sequence) {
        ObjectRef::String(_) => {
            string_ref(ctx, sequence, index).map(|c| Word::character(u32::from(c)))
        }
        ObjectRef::SimpleVector(_) => simple_vector_ref(ctx, sequence, index),
        ObjectRef::SpecializedArray(_) => specialized_array_ref(ctx, sequence, index),
        ObjectRef::Array(_) => ncl_arrays::array_row_major_ref(ctx, sequence, index),
        ObjectRef::Cons(_) => car(ctx, cursor),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject non-sequences
    }
}

fn set_element(
    ctx: &mut ThreadContext,
    sequence: Word,
    cursor: Word,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    match classify_object(ctx, sequence) {
        ObjectRef::String(_) => {
            let character = value
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)?;
            string_set(ctx, sequence, index, character)
        }
        ObjectRef::SimpleVector(_) => simple_vector_set(ctx, sequence, index, value),
        ObjectRef::SpecializedArray(_) => specialized_array_set(ctx, sequence, index, value),
        ObjectRef::Array(_) => ncl_arrays::array_row_major_set(ctx, sequence, index, value),
        ObjectRef::Cons(_) => rplaca(ctx, cursor, value).map(|_| ()),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject non-sequences
    }
}

fn is_character_type(ctx: &ThreadContext, element_type: Word) -> Result<bool, ObjectError> {
    if element_type == Word::NIL {
        return Ok(true);
    }
    if !matches!(classify_object(ctx, element_type), ObjectRef::Symbol(_)) {
        return Ok(false);
    }
    Ok(matches!(
        symbol_text(ctx, element_type)?.as_str(),
        "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR"
    ))
}

type Visitor<'a> = dyn FnMut(&mut ThreadContext, Word) -> Result<(), ObjectError> + 'a;

/// Apply `visit` to the elements `start..end` of `sequence` in order.
fn each_element(
    ctx: &mut ThreadContext,
    sequence: RootSlot<'_>,
    start: usize,
    end: usize,
    visit: &mut Visitor<'_>,
) -> Result<(), ObjectError> {
    let mut cursor = first_cons(ctx, *sequence, start)?;
    for index in start..end {
        let value = element(ctx, *sequence, cursor, index)?;
        with_root(ctx, &mut cursor, |ctx, _| visit(ctx, value))?;
        if cursor != Word::NIL {
            cursor = cdr(ctx, cursor)?;
        }
    }
    Ok(())
}

fn write_element_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
    value: Word,
) -> Result<(), ObjectError> {
    if let Some(code) = value.as_character() {
        let character = char::from_u32(code).ok_or(ObjectError::TypeError)?;
        write_to_stream(ctx, runtime, stream, character)
    } else {
        write_byte_to_stream(ctx, runtime, stream, value)
    }
}

/// Append what a file stream stores for `value`, or return `false` when it cannot store `value`.
fn append_element(ctx: &ThreadContext, stream: Stream, value: Word, octets: &mut Vec<u8>) -> bool {
    if let Some(character) = value.as_character().and_then(char::from_u32) {
        octets.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        return true;
    }
    let encoded = stream_state(ctx, stream)
        .and_then(|state| file_element(ctx, state))
        .and_then(|format| format.encode(ctx, value));
    let Ok(Some(encoded)) = encoded else {
        return false;
    };
    octets.extend(encoded);
    true
}

/// Write the elements `start..end` of `sequence` to a file stream, opening its file once.
///
/// The elements before one that the stream cannot store reach the file before the error does.
fn write_elements_to_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: RootSlot<'_>,
    sequence: RootSlot<'_>,
    start: usize,
    end: usize,
) -> Result<(), ObjectError> {
    let mut octets = Vec::new();
    let visited = each_element(ctx, sequence, start, end, &mut |ctx, value| {
        let file = Stream::from_word(*stream);
        if append_element(ctx, file, value, &mut octets) {
            return Ok(());
        }
        write_octets(ctx, file, &std::mem::take(&mut octets))?;
        write_element_to_stream(ctx, runtime, file, value)
    });
    write_octets(ctx, Stream::from_word(*stream), &octets)?;
    visited
}

pub fn write_sequence_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut stream = stream_or_default(ctx, runtime, args, 1, "*STANDARD-OUTPUT*")?.into();
    let (start, end) = with_root(ctx, &mut stream, |ctx, _| {
        let length = sequence_length(ctx, args.required(0)?)?;
        bounds(ctx, runtime, args, 2, length)
    })?;
    let leaf = resolve(ctx, Stream::from_word(stream))?;
    if is_gray(ctx, leaf) {
        let arguments = [
            leaf.into(),
            args.required(0)?,
            index_word(start)?,
            index_word(end)?,
        ];
        call_gray(ctx, runtime, "STREAM-WRITE-SEQUENCE", &arguments)?;
        return args.required(0);
    }
    if kind_of(ctx, leaf)? == StreamKind::StringOutput
        && matches!(
            classify_object(ctx, args.required(0)?),
            ObjectRef::String(_)
        )
    {
        let sequence = args.required(0)?;
        return with_roots(ctx, &[sequence, stream], |ctx, roots| {
            let sequence = *roots.first().ok_or(ObjectError::Layout)?;
            let stream = *roots.get(1).ok_or(ObjectError::Layout)?;
            write_string_to_stream(
                ctx,
                runtime,
                Stream::from_word(*stream),
                *sequence,
                start,
                end,
            )?;
            Ok(*sequence)
        });
    }
    let file = writes_file(ctx, leaf);
    let target = if file { leaf.into() } else { stream };
    with_roots(ctx, &[args.required(0)?, target], |ctx, roots| {
        let sequence = *roots.first().ok_or(ObjectError::Layout)?;
        let target = *roots.get(1).ok_or(ObjectError::Layout)?;
        if file {
            write_elements_to_file(ctx, runtime, target, sequence, start, end)?;
        } else {
            each_element(ctx, sequence, start, end, &mut |ctx, value| {
                write_element_to_stream(ctx, runtime, Stream::from_word(*target), value)
            })?;
        }
        Ok(*sequence)
    })
}

pub fn read_sequence_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let length = sequence_length(ctx, args.required(0)?)?;
    let (start, end) = bounds(ctx, runtime, args, 2, length)?;
    let stream = stream_from_args(ctx, runtime, args, 1)?;
    let leaf = resolve(ctx, stream)?;
    if is_gray(ctx, leaf) {
        let arguments = [
            leaf.into(),
            args.required(0)?,
            index_word(start)?,
            index_word(end)?,
        ];
        return call_gray(ctx, runtime, "STREAM-READ-SEQUENCE", &arguments);
    }
    let mut sequence = args.required(0)?;
    with_root(ctx, &mut sequence, |ctx, sequence| {
        let mut stream = stream.into();
        with_root(ctx, &mut stream, |ctx, stream| {
            let unit = if matches!(classify_object(ctx, *sequence), ObjectRef::String(_)) {
                Unit::Character
            } else {
                let element_type = element_type_of(ctx, runtime, Stream::from_word(*stream))?;
                if is_character_type(ctx, element_type)? {
                    Unit::Character
                } else {
                    Unit::Byte
                }
            };
            let mut cursor = first_cons(ctx, *sequence, start)?;
            for index in start..end {
                let value = with_root(ctx, &mut cursor, |ctx, _| {
                    next_unit(ctx, runtime, Stream::from_word(*stream), unit)
                })?;
                let Some(value) = value else {
                    return index_word(index);
                };
                set_element(ctx, *sequence, cursor, index, value)?;
                if cursor != Word::NIL {
                    cursor = cdr(ctx, cursor)?;
                }
            }
            index_word(end)
        })
    })
}

fn index_word(index: usize) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(
        i64::try_from(index).map_err(|_| ObjectError::Layout)?,
    ))
}
