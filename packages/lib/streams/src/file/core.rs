use super::{CLOSED, StreamKind};
use ncl_object::{
    ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object, make_simple_vector,
    make_string, symbol_name, symbol_package, with_root, with_roots,
};
use ncl_streams::make_stream;

/// The designator the stream was opened on, which `NCL-EXT::%STREAM-PATHNAME` reports.
pub const FILE_PATHNAME: usize = 3;
/// The [`super::ElementFormat::code`] of the elements.
pub const FILE_ELEMENT: usize = 4;
pub const FILE_EPOCH: usize = 5;
pub const FILE_ID: usize = 6;
/// The first octet buffered by an input file stream.
pub const FILE_DATA: usize = 7;

pub fn text(ctx: &ThreadContext, value: Word) -> Result<String, ObjectError> {
    ncl_arrays::string_text(ctx, value)?
        .map(|characters| characters.into_iter().collect())
        .ok_or(ObjectError::TypeError)
}

pub fn symbol_text(ctx: &ThreadContext, value: Word) -> Result<String, ObjectError> {
    text(ctx, symbol_name(ctx, value)?)
}

pub fn keyword_text(
    ctx: &ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<String, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, value) else {
        return Err(ObjectError::TypeError);
    };
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::TypeError)?;
    if symbol_package(ctx, symbol)? != package {
        return Err(ObjectError::TypeError);
    }
    symbol_text(ctx, value)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExistsPolicy {
    Error,
    Nil,
    Append,
    Overwrite,
    Rename,
    Supersede,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MissingPolicy {
    Error,
    Nil,
    Create,
}

pub fn exists_policy(
    ctx: &ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<ExistsPolicy, ObjectError> {
    if value == Word::NIL {
        return Ok(ExistsPolicy::Nil);
    }
    match keyword_text(ctx, runtime, value)?.as_str() {
        "ERROR" => Ok(ExistsPolicy::Error),
        "APPEND" => Ok(ExistsPolicy::Append),
        "OVERWRITE" => Ok(ExistsPolicy::Overwrite),
        "RENAME" => Ok(ExistsPolicy::Rename),
        "SUPERSEDE" | "NEW-VERSION" | "RENAME-AND-DELETE" => Ok(ExistsPolicy::Supersede),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown policies
    }
}

pub fn missing_policy(
    ctx: &ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<MissingPolicy, ObjectError> {
    if value == Word::NIL {
        return Ok(MissingPolicy::Nil);
    }
    match keyword_text(ctx, runtime, value)?.as_str() {
        "ERROR" => Ok(MissingPolicy::Error),
        "CREATE" => Ok(MissingPolicy::Create),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown policies
    }
}

/// The options of `OPEN` that the stream keeps.
#[derive(Clone, Copy)]
pub struct FileAttributes {
    pub pathname: Word,
    pub direction: Word,
    pub element_type: Word,
    pub external_format: Word,
}

/// What a new file stream starts from.
pub struct FileStreamSpec<'a> {
    pub path: &'a str,
    pub kind: StreamKind,
    pub closed: bool,
    /// The position in octets.
    pub position: usize,
    /// The [`super::ElementFormat::code`] of the elements.
    pub element: i64,
    pub contents: &'a [u8],
    pub interactive: bool,
    pub file: Option<std::fs::File>,
}

pub fn make_file_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    attributes: FileAttributes,
    spec: FileStreamSpec<'_>,
) -> Result<Word, ObjectError> {
    let position = i64::try_from(spec.position).map_err(|_| ObjectError::Layout)?;
    let (kind, position) = if spec.closed {
        (CLOSED, spec.kind.code())
    } else {
        (spec.kind.code(), position)
    };
    let handle = spec.file.map(super::handles::insert).transpose()?;
    let fields = [
        attributes.pathname,
        attributes.direction,
        attributes.element_type,
        attributes.external_format,
    ];
    let result = with_roots(ctx, &fields, |ctx, fields| {
        let [pathname, direction, element_type, external_format] = fields else {
            return Err(ObjectError::Layout);
        };
        let mut path = make_string(ctx, runtime, &spec.path.chars().collect::<Vec<_>>())?;
        let state = with_root(ctx, &mut path, |ctx, path| {
            let mut state = vec![
                Word::fixnum(kind),
                Word::fixnum(position),
                *path,
                **pathname,
                Word::fixnum(spec.element),
                handle.map_or(Word::NIL, |(epoch, _)| Word::fixnum(epoch)),
                handle.map_or(Word::NIL, |(_, id)| Word::fixnum(id)),
            ];
            let contents = spec.contents.iter();
            state.extend(contents.map(|octet| Word::fixnum(i64::from(*octet))));
            make_simple_vector(ctx, runtime, &state)
        })?;
        let implementation = if spec.interactive {
            Word::TRUE
        } else {
            Word::NIL
        };
        Ok(make_stream(
            ctx,
            runtime,
            **direction,
            **element_type,
            **external_format,
            state,
            implementation,
        )?
        .into())
    });
    if result.is_err()
        && let Some((epoch, id)) = handle
    {
        super::handles::remove(epoch, id)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{FileAttributes, FileStreamSpec, StreamKind, make_file_stream};
    use ncl_object::{Runtime, ThreadContext, Word};

    fn attributes() -> FileAttributes {
        FileAttributes {
            pathname: Word::NIL,
            direction: Word::NIL,
            element_type: Word::NIL,
            external_format: Word::NIL,
        }
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn unrepresentable_initial_position_is_rejected() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        let spec = FileStreamSpec {
            path: "unused",
            kind: StreamKind::FileInput,
            closed: false,
            position: usize::MAX,
            element: 0,
            contents: &[],
            interactive: false,
            file: None,
        };
        assert!(make_file_stream(&mut ctx, &runtime, attributes(), spec).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn failed_stream_allocation_releases_its_file() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut ctx = ThreadContext::new();
        let path =
            std::env::temp_dir().join(format!("ncl-stream-allocation-{}", std::process::id()));
        std::fs::write(&path, b"content").unwrap_or_else(|error| panic!("fixture: {error}"));
        let file = std::fs::File::open(&path).unwrap_or_else(|error| panic!("open: {error}"));
        let spec = FileStreamSpec {
            path: path.to_str().unwrap_or_else(|| panic!("non-UTF-8 path")),
            kind: StreamKind::FileInput,
            closed: false,
            position: 0,
            element: 0,
            contents: &[],
            interactive: false,
            file: Some(file),
        };
        assert!(make_file_stream(&mut ctx, &runtime, attributes(), spec).is_err());
        let held = std::fs::read_dir("/proc/self/fd")
            .unwrap_or_else(|error| panic!("descriptors: {error}"))
            .filter_map(Result::ok)
            .filter_map(|entry| std::fs::read_link(entry.path()).ok())
            .any(|target| target == path);
        std::fs::remove_file(&path).unwrap_or_else(|error| panic!("cleanup: {error}"));
        assert!(!held, "failed allocation retained the open file");
    }
}
