//! Queries that composite streams answer on behalf of their components.

use super::{
    ObjectError, Package, Runtime, SYNONYM_DEPTH_LIMIT, Stream, StreamKind, ThreadContext, Word,
    call_gray, car, cdr, component, is_gray, kind_of, resolve, slot,
};
use ncl_streams::{stream_element_type, stream_external_format};

/// Reject a composite stream that contains itself, which no operation could finish.
pub fn require_finite(
    ctx: &ThreadContext,
    stream: Stream,
    depth: usize,
) -> Result<(), ObjectError> {
    if depth > SYNONYM_DEPTH_LIMIT {
        return Err(ObjectError::TypeError);
    }
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) {
        return Ok(());
    }
    let kind = kind_of(ctx, stream)?;
    if matches!(kind, StreamKind::TwoWay | StreamKind::Echo) {
        require_finite(ctx, component(ctx, stream, 1)?, depth + 1)?;
        require_finite(ctx, component(ctx, stream, 2)?, depth + 1)?;
    }
    if matches!(kind, StreamKind::Broadcast | StreamKind::Concatenated) {
        let mut list = slot(ctx, stream, 1)?;
        while list != Word::NIL {
            require_finite(ctx, Stream::from_word(car(ctx, list)?), depth + 1)?;
            list = cdr(ctx, list)?;
        }
    }
    Ok(())
}

/// The stream that answers attribute queries for `stream`, or `None` for an empty broadcast.
pub fn attribute_source(
    ctx: &ThreadContext,
    stream: Stream,
) -> Result<Option<Stream>, ObjectError> {
    require_finite(ctx, stream, 0)?;
    let stream = resolve(ctx, stream)?;
    if is_gray(ctx, stream) || kind_of(ctx, stream)? != StreamKind::Broadcast {
        return Ok(Some(stream));
    }
    let mut list = slot(ctx, stream, 1)?;
    let mut final_component = None;
    while list != Word::NIL {
        final_component = Some(Stream::from_word(car(ctx, list)?));
        list = cdr(ctx, list)?;
    }
    final_component.map_or(Ok(None), |component| attribute_source(ctx, component))
}

pub fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

pub fn element_type_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<Word, ObjectError> {
    let Some(source) = attribute_source(ctx, stream)? else {
        return Ok(Word::TRUE);
    };
    if is_gray(ctx, source) {
        return call_gray(ctx, runtime, "%ELEMENT-TYPE", &[source.into()]);
    }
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
        | StreamKind::FileInput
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
    if let Some(source) = attribute_source(ctx, stream)?
        && !is_gray(ctx, source)
    {
        return stream_external_format(ctx, source);
    }
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    Ok(Package::from_word(package)
        .intern(ctx, runtime, "DEFAULT")?
        .0)
}
