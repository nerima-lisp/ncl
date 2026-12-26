use std::io::{self, Read};
use std::path::Path;

use ncl_object::{
    HeapRootedWord, ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object,
};

const LIMIT: usize = 256 * 1024 * 1024;

pub fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    if file
        .metadata()
        .is_ok_and(|metadata| metadata.len() > u64::try_from(LIMIT).unwrap_or(u64::MAX))
    {
        return Err(too_large());
    }
    read_bounded(file, LIMIT)
}

fn too_large() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "input exceeds size limit")
}

fn read_bounded(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let take = u64::try_from(limit)
        .ok()
        .and_then(|value| value.checked_add(1))
        .ok_or_else(too_large)?;
    reader.take(take).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

enum TextError<E> {
    Input(E),
    TooLarge,
}

fn read_text<E>(
    mut next: impl FnMut() -> Result<Option<char>, E>,
    limit: usize,
) -> Result<String, TextError<E>> {
    let mut text = String::new();
    loop {
        let Some(ch) = next().map_err(TextError::Input)? else {
            return Ok(text);
        };
        if ch.len_utf8() > limit - text.len() {
            return Err(TextError::TooLarge);
        }
        text.push(ch);
    }
}

pub(super) fn read_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: &HeapRootedWord,
) -> Result<String, ObjectError> {
    let result = read_text(
        || {
            let next = super::support::call_output_builtin(
                ctx,
                runtime,
                "READ-CHAR",
                &[stream.get(), Word::NIL, Word::NIL],
            )?;
            let ObjectRef::Character(code) = classify_object(ctx, next) else {
                return Ok(None);
            };
            char::from_u32(code).map(Some).ok_or(ObjectError::Layout)
        },
        LIMIT,
    );
    match result {
        Ok(text) => Ok(text),
        Err(TextError::Input(error)) => Err(error),
        Err(TextError::TooLarge) => Err(crate::file_environment::signal::signal_file_error(
            ctx, runtime, stream,
        )),
    }
}

#[cfg(test)]
#[path = "limited_tests.rs"]
mod tests;
