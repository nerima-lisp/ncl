use super::{
    ElementFormat, FILE_DATA, FILE_ELEMENT, FILE_PATH, ObjectError, POSITION, Runtime, StreamKind,
    ThreadContext, Word, ensure_open, position, set_position, simple_vector_ref, state_kind, text,
};
use crate::type_error::specified_type_error;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};

pub fn file_path(ctx: &ThreadContext, state: Word) -> Result<String, ObjectError> {
    text(ctx, simple_vector_ref(ctx, state, FILE_PATH)?)
}

/// The encoding of the elements of the file stream behind `state`.
pub fn file_element(ctx: &ThreadContext, state: Word) -> Result<ElementFormat, ObjectError> {
    let code = simple_vector_ref(ctx, state, FILE_ELEMENT)?.as_fixnum();
    ElementFormat::from_code(code.ok_or(ObjectError::Layout)?)
}

pub fn file_byte_length(ctx: &ThreadContext, state: Word) -> Result<usize, ObjectError> {
    fs::metadata(file_path(ctx, state)?)
        .map_err(|_| ObjectError::Layout)?
        .len()
        .try_into()
        .map_err(|_| ObjectError::Layout)
}

pub fn write_bytes(ctx: &mut ThreadContext, state: Word, bytes: &[u8]) -> Result<(), ObjectError> {
    ensure_open(ctx, state)?;
    let kind = state_kind(ctx, state)?;
    let path = file_path(ctx, state)?;
    let position = position(ctx, state, POSITION)?;
    let mut file = fs::OpenOptions::new();
    file.write(true);
    if kind == StreamKind::FileIo {
        file.read(true);
    } else if kind != StreamKind::FileOutput {
        return Err(ObjectError::TypeError);
    }
    let mut file = file.open(path).map_err(|_| ObjectError::Layout)?;
    file.seek(SeekFrom::Start(
        u64::try_from(position).map_err(|_| ObjectError::Layout)?,
    ))
    .map_err(|_| ObjectError::Layout)?;
    file.write_all(bytes).map_err(|_| ObjectError::Layout)?;
    file.flush().map_err(|_| ObjectError::Layout)?;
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
    let octets = if state_kind(ctx, state)? == StreamKind::FileIo {
        read_file(&file_path(ctx, state)?, position, count).map_err(|_| ObjectError::Layout)?
    } else {
        buffered_octets(ctx, state, position, count)?
    };
    if octets.len() < count {
        return Ok(None);
    }
    set_position(ctx, state, POSITION, position.saturating_add(count))?;
    Ok(Some(octets))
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

fn read_file(path: &str, position: usize, count: usize) -> std::io::Result<Vec<u8>> {
    let offset = u64::try_from(position).map_err(std::io::Error::other)?;
    let limit = u64::try_from(count).map_err(std::io::Error::other)?;
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut octets = Vec::with_capacity(count);
    file.take(limit).read_to_end(&mut octets)?;
    Ok(octets)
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
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(file_path(ctx, state)?)
        .map_err(|_| ObjectError::Layout)?;
    file.flush().map_err(|_| ObjectError::Layout)
}
