use super::{
    ElementFormat, FILE_DATA, FILE_ELEMENT, FILE_ID, ObjectError, POSITION, Runtime, StreamKind,
    ThreadContext, Word, ensure_open, position, set_position, simple_vector_ref, state_kind,
};
use crate::type_error::specified_type_error;
use std::io::{Read, Seek, SeekFrom, Write};

/// The encoding of the elements of the file stream behind `state`.
pub fn file_element(ctx: &ThreadContext, state: Word) -> Result<ElementFormat, ObjectError> {
    let code = simple_vector_ref(ctx, state, FILE_ELEMENT)?.as_fixnum();
    ElementFormat::from_code(code.ok_or(ObjectError::Layout)?)
}

pub fn file_byte_length(ctx: &ThreadContext, state: Word) -> Result<usize, ObjectError> {
    super::handles::get(ctx, state)?
        .file
        .metadata()
        .map_err(|_| ObjectError::Layout)?
        .len()
        .try_into()
        .map_err(|_| ObjectError::Layout)
}

pub fn write_bytes(ctx: &mut ThreadContext, state: Word, bytes: &[u8]) -> Result<(), ObjectError> {
    ensure_open(ctx, state)?;
    let kind = state_kind(ctx, state)?;
    let position = position(ctx, state, POSITION)?;
    if kind != StreamKind::FileIo && kind != StreamKind::FileOutput {
        return Err(ObjectError::TypeError);
    }
    let handle = super::handles::get(ctx, state)?;
    let _guard = handle.io.lock().map_err(|_| ObjectError::Layout)?;
    let mut file = &*handle.file;
    file.seek(SeekFrom::Start(
        u64::try_from(position).map_err(|_| ObjectError::Layout)?,
    ))
    .map_err(|_| ObjectError::Layout)?;
    file.write_all(bytes).map_err(|_| ObjectError::Layout)?;
    set_position(ctx, state, POSITION, position.saturating_add(bytes.len()))
}

/// Write one integer in the element format of the file stream behind `state`.
pub fn write_element(
    ctx: &mut ThreadContext,
    state: Word,
    element_type: Word,
    value: Word,
) -> Result<(), ObjectError> {
    let Some(octets) = file_element(ctx, state)?.encode(ctx, value)? else {
        return Err(specified_type_error(ctx, value, element_type));
    };
    write_bytes(ctx, state, &octets)
}

/// Take the next `count` octets of a file stream, or `None` when fewer are left.
pub fn take_octets(
    ctx: &mut ThreadContext,
    state: Word,
    count: usize,
) -> Result<Option<Vec<u8>>, ObjectError> {
    let position = position(ctx, state, POSITION)?;
    let kind = state_kind(ctx, state)?;
    let has_handle = simple_vector_ref(ctx, state, FILE_ID)? != Word::NIL;
    let octets = if kind == StreamKind::FileIo || has_handle {
        let handle = super::handles::get(ctx, state)?;
        let mut guard = handle.io.lock().map_err(|_| ObjectError::Layout)?;
        let mut file = &*handle.file;
        if kind == StreamKind::FileIo {
            file.seek(SeekFrom::Start(
                u64::try_from(position).map_err(|_| ObjectError::Layout)?,
            ))
            .map_err(|_| ObjectError::Layout)?;
        }
        let mut octets = Vec::with_capacity(count);
        if kind == StreamKind::FileInput {
            while octets.len() < count {
                if let Some(byte) = guard.pop_front() {
                    octets.push(byte);
                } else {
                    let mut byte = [0_u8; 1];
                    if file.read(&mut byte).map_err(|_| ObjectError::Layout)? == 0 {
                        break;
                    }
                    let [value] = byte;
                    octets.push(value);
                }
            }
        } else {
            let limit = u64::try_from(count).map_err(|_| ObjectError::Layout)?;
            file.take(limit)
                .read_to_end(&mut octets)
                .map_err(|_| ObjectError::Layout)?;
        }
        octets
    } else {
        buffered_octets(ctx, state, position, count)?
    };
    if octets.len() < count {
        return Ok(None);
    }
    set_position(ctx, state, POSITION, position.saturating_add(count))?;
    Ok(Some(octets))
}

pub fn interactive_input_buffered(
    ctx: &ThreadContext,
    state: Word,
) -> Result<Option<bool>, ObjectError> {
    if state_kind(ctx, state)? != StreamKind::FileInput
        || simple_vector_ref(ctx, state, FILE_ID)? == Word::NIL
    {
        return Ok(None);
    }
    let handle = super::handles::get(ctx, state)?;
    let queue = handle.io.lock().map_err(|_| ObjectError::Layout)?;
    Ok(Some(!queue.is_empty()))
}

pub fn unread_interactive(
    ctx: &ThreadContext,
    state: Word,
    character: char,
) -> Result<bool, ObjectError> {
    if state_kind(ctx, state)? != StreamKind::FileInput
        || simple_vector_ref(ctx, state, FILE_ID)? == Word::NIL
    {
        return Ok(false);
    }
    let handle = super::handles::get(ctx, state)?;
    let mut bytes = [0; 4];
    let mut queue = handle.io.lock().map_err(|_| ObjectError::Layout)?;
    for byte in character.encode_utf8(&mut bytes).as_bytes().iter().rev() {
        queue.push_front(*byte);
    }
    drop(queue);
    Ok(true)
}

/// Take one integer in the element format of the file stream behind `state`.
pub fn take_element(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    state: Word,
) -> Result<Option<Word>, ObjectError> {
    let element = file_element(ctx, state)?;
    take_octets(ctx, state, element.octets())?
        .map(|octets| element.decode(ctx, runtime, octets))
        .transpose()
}

/// At most `count` octets of the contents an input file stream holds in its state.
fn buffered_octets(
    ctx: &ThreadContext,
    state: Word,
    position: usize,
    count: usize,
) -> Result<Vec<u8>, ObjectError> {
    let length = ncl_object::simple_vector_length(ctx, state)?;
    let start = FILE_DATA.saturating_add(position);
    (start..length)
        .take(count)
        .map(|index| {
            simple_vector_ref(ctx, state, index)?
                .as_fixnum()
                .and_then(|octet| u8::try_from(octet).ok())
                .ok_or(ObjectError::Layout)
        })
        .collect()
}

pub fn flush_file_stream(ctx: &ThreadContext, state: Word) -> Result<(), ObjectError> {
    let kind = state_kind(ctx, state)?;
    if kind != StreamKind::FileOutput && kind != StreamKind::FileIo {
        return Ok(());
    }
    let handle = super::handles::get(ctx, state)?;
    let _guard = handle.io.lock().map_err(|_| ObjectError::Layout)?;
    Ok(())
}
