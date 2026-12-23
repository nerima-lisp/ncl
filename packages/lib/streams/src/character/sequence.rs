use super::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, Stream, ThreadContext, Unit,
    Word, bounds, call_gray, car, cdr, classify_object, element_type_of, is_gray, next_unit,
    resolve, simple_vector_length, simple_vector_ref, simple_vector_set, stream_or_default,
    string_length, string_ref, write_byte_to_stream, write_to_stream,
};
use crate::file::symbol_text;
use ncl_object::{
    rplaca, specialized_array_ref, specialized_array_set, string_set, with_root, with_roots,
};

fn sequence_length(ctx: &ThreadContext, sequence: Word) -> Result<usize, ObjectError> {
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
                return Err(ObjectError::TypeError);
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
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject non-sequences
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
    let sequence = args.required(0)?;
    with_roots(ctx, &[sequence, stream], |ctx, roots| {
        let sequence = roots.first().ok_or(ObjectError::Layout)?;
        let stream = roots.get(1).ok_or(ObjectError::Layout)?;
        let mut cursor = first_cons(ctx, **sequence, start)?;
        for index in start..end {
            let value = element(ctx, **sequence, cursor, index)?;
            with_root(ctx, &mut cursor, |ctx, _| {
                let target = Stream::from_word(**stream);
                if let Some(code) = value.as_character() {
                    let character = char::from_u32(code).ok_or(ObjectError::TypeError)?;
                    write_to_stream(ctx, runtime, target, character)
                } else {
                    let byte = value
                        .as_fixnum()
                        .and_then(|byte| u8::try_from(byte).ok())
                        .ok_or(ObjectError::TypeError)?;
                    write_byte_to_stream(ctx, runtime, target, byte)
                }
            })?;
            if cursor != Word::NIL {
                cursor = cdr(ctx, cursor)?;
            }
        }
        Ok(**sequence)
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
    let leaf = resolve(ctx, Stream::from_word(args.required(1)?))?;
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
    let stream = Stream::from_word(args.required(1)?);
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
