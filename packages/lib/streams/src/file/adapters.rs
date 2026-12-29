use super::{
    BuiltinArgs, DATA, ElementFormat, ExistsPolicy, FILE_DATA, FILE_PATHNAME, FileAttributes,
    FileStreamSpec, MissingPolicy, MultipleValues, ObjectError, ObjectRef, Runtime, Stream,
    StreamKind, ThreadContext, Word, classify_object, element_format, ensure_open, exists_policy,
    file_byte_length, file_element, make_file_stream, missing_policy, simple_vector_ref,
    state_kind, stream_external_format, stream_from_args, stream_state, symbol_text, text,
};
use crate::character::{
    attribute_source, character_type, is_gray, keyword_values, opened_kind, resolve,
};
use crate::type_error::{named_type_error, type_error};
use ncl_object::typed::ConditionErrorData;
use ncl_object::{FileError, LispError, ObjectType, simple_vector_length};
use std::fs;
use std::io::{IsTerminal, Read};

const OPEN_OPTIONS: [&str; 5] = [
    "DIRECTION",
    "ELEMENT-TYPE",
    "IF-EXISTS",
    "IF-DOES-NOT-EXIST",
    "EXTERNAL-FORMAT",
];

/// Open the file named by a string with the supplied stream options.
///
/// # Errors
/// Returns an error when the arguments or file operation are invalid.
pub fn open_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let namestring = args.required(0)?;
    let Some(path) = ncl_arrays::string_text(ctx, namestring)? else {
        return Err(type_error(ctx, namestring, ObjectType::String));
    };
    open_file(ctx, runtime, &String::from_iter(path), args)
}

/// The element format that `:ELEMENT-TYPE` asks for, or `None` for characters.
fn requested_format(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Option<ElementFormat>, ObjectError> {
    let [_, element_type, ..] = keyword_values(ctx, runtime, args, 1, OPEN_OPTIONS)?;
    let Some(element_type) = element_type else {
        return Ok(None);
    };
    if is_default_keyword(ctx, element_type)? {
        return Ok(None);
    }
    match ncl_types::expand_deftype_specifier(ctx, runtime, element_type) {
        Ok(expanded) => element_format(ctx, expanded),
        Err(ncl_types::TypeError::Object(error)) => Err(error),
        Err(_) => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) the specifier is not a type
    }
}

/// Open the host file `path` with the options that follow the first argument.
///
/// The first argument is the pathname designator that the stream and any `FILE-ERROR` report.
///
/// # Errors
/// Returns an error when the arguments or file operation are invalid.
pub fn open_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    path: &str,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    // Expanding a type and interning can collect, so both come before any argument is kept.
    let element = ElementFormat::code(requested_format(ctx, runtime, args)?)?;
    let character = character_type(ctx, runtime)?;
    let [direction, element_type, if_exists, if_missing, format] =
        keyword_values(ctx, runtime, args, 1, OPEN_OPTIONS)?;
    let element_type = match element_type {
        Some(word) if !is_default_keyword(ctx, word)? => word,
        Some(_) | None => character,
    };
    let direction = direction.unwrap_or(Word::NIL);
    let file = Opening {
        path,
        element,
        attributes: FileAttributes {
            pathname: args.required(0)?,
            direction,
            element_type,
            external_format: format.unwrap_or(Word::NIL),
        },
    };
    let if_exists = if_exists.map(|word| exists_policy(ctx, word)).transpose()?;
    let if_missing = if_missing
        .map(|word| missing_policy(ctx, word))
        .transpose()?;
    match symbol_text(ctx, direction)?.as_str() {
        "INPUT" | "NIL" => file.input(ctx, runtime, if_missing),
        "OUTPUT" => {
            let if_exists = (if_exists, ExistsPolicy::Supersede);
            file.writable(ctx, runtime, StreamKind::FileOutput, if_exists, if_missing)
        }
        "IO" => {
            let if_exists = (if_exists, ExistsPolicy::Overwrite);
            file.writable(ctx, runtime, StreamKind::FileIo, if_exists, if_missing)
        }
        "PROBE" => file.probe(ctx, runtime, if_missing),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unknown directions
    }
}

/// A file to open. Nothing may allocate Lisp objects before the stream takes its attributes.
struct Opening<'a> {
    path: &'a str,
    element: i64,
    attributes: FileAttributes,
}

impl Opening<'_> {
    const fn error(&self, ctx: &mut ThreadContext, kind: FileError) -> ObjectError {
        ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::FileError {
            kind,
            pathname: self.attributes.pathname,
        }));
        ObjectError::TypeError
    }

    fn os_error(&self, ctx: &mut ThreadContext, error: &std::io::Error) -> ObjectError {
        let kind = match error.kind() {
            std::io::ErrorKind::NotFound => FileError::NotFound,
            std::io::ErrorKind::PermissionDenied => FileError::PermissionDenied,
            _ => FileError::InvalidPath, // check-added-lines: allow(wildcard) remaining filesystem errors are path errors
        };
        self.error(ctx, kind)
    }

    fn create_new(
        &self,
        read: bool,
        permissions: Option<fs::Permissions>,
    ) -> std::io::Result<fs::File> {
        let mut path = std::path::PathBuf::from(self.path);
        for _ in 0..40 {
            let mut options = fs::OpenOptions::new();
            options.read(read).write(true).create_new(true);
            #[cfg(unix)]
            if let Some(permissions) = &permissions {
                use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
                options.mode(permissions.mode());
            }
            match options.open(&path) {
                Ok(file) => {
                    if let Some(permissions) = permissions {
                        file.set_permissions(permissions)?;
                    }
                    return Ok(file);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let target = fs::read_link(&path)?;
                    path = if target.is_absolute() {
                        target
                    } else {
                        match path.parent() {
                            Some(parent) => parent.join(target),
                            None => target,
                        }
                    };
                }
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "too many symbolic links",
        ))
    }

    /// Whether the file exists once `policy` has dealt with a missing one.
    fn provide(&self, ctx: &mut ThreadContext, policy: MissingPolicy) -> Result<bool, ObjectError> {
        match fs::metadata(self.path) {
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(self.os_error(ctx, &error)),
        }
        match policy {
            MissingPolicy::Nil => Ok(false),
            MissingPolicy::Error => Err(self.error(ctx, FileError::NotFound)),
            MissingPolicy::Create => self
                .create_new(false, None)
                .map(|_| true)
                .map_err(|error| self.os_error(ctx, &error)),
        }
    }

    fn rename_existing(&self, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
        for index in 0..1024 {
            let mut backup = std::ffi::OsString::from(self.path);
            backup.push(format!(".ncl-backup-{index}"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&backup)
            {
                Ok(reservation) => {
                    drop(reservation);
                    if let Err(error) = fs::rename(self.path, &backup) {
                        let _ = fs::remove_file(&backup);
                        return Err(self.os_error(ctx, &error));
                    }
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(self.os_error(ctx, &error)),
            }
        }
        Err(self.error(ctx, FileError::InvalidPath))
    }

    const fn spec(&self, kind: StreamKind) -> FileStreamSpec<'_> {
        FileStreamSpec {
            path: self.path,
            kind,
            closed: false,
            position: 0,
            element: self.element,
            contents: &[],
            interactive: false,
            file: None,
        }
    }

    /// `:PROBE` yields a closed stream, and NIL for a missing file by default.
    fn probe(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        if_missing: Option<MissingPolicy>,
    ) -> Result<Word, ObjectError> {
        if !self.provide(ctx, if_missing.unwrap_or(MissingPolicy::Nil))? {
            return Ok(Word::NIL);
        }
        let spec = FileStreamSpec {
            closed: true,
            ..self.spec(StreamKind::FileInput)
        };
        make_file_stream(ctx, runtime, self.attributes, spec)
    }

    fn input(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        if_missing: Option<MissingPolicy>,
    ) -> Result<Word, ObjectError> {
        if !self.provide(ctx, if_missing.unwrap_or(MissingPolicy::Error))? {
            return Ok(Word::NIL);
        }
        let mut contents = Vec::new();
        let mut file = fs::File::open(self.path).map_err(|error| self.os_error(ctx, &error))?;
        let interactive = file.is_terminal();
        if !interactive {
            file.read_to_end(&mut contents)
                .map_err(|error| self.os_error(ctx, &error))?;
        }
        let spec = FileStreamSpec {
            contents: &contents,
            interactive,
            file: interactive.then_some(file),
            ..self.spec(StreamKind::FileInput)
        };
        make_file_stream(ctx, runtime, self.attributes, spec)
    }

    fn writable_rename(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        kind: StreamKind,
        if_missing: MissingPolicy,
    ) -> Result<Word, ObjectError> {
        let permissions = match fs::metadata(self.path) {
            Ok(metadata) => {
                self.rename_existing(ctx)?;
                Some(metadata.permissions())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => match if_missing {
                MissingPolicy::Nil => return Ok(Word::NIL),
                MissingPolicy::Error => return Err(self.error(ctx, FileError::NotFound)),
                MissingPolicy::Create => None,
            },
            Err(error) => return Err(self.os_error(ctx, &error)),
        };
        let file = self
            .create_new(kind == StreamKind::FileIo, permissions)
            .map_err(|error| self.os_error(ctx, &error))?;
        let spec = FileStreamSpec {
            interactive: file.is_terminal(),
            file: Some(file),
            ..self.spec(kind)
        };
        make_file_stream(ctx, runtime, self.attributes, spec)
    }

    /// Open for `:OUTPUT` or `:IO`. `if_exists` pairs the requested policy with the default.
    fn writable(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        kind: StreamKind,
        if_exists: (Option<ExistsPolicy>, ExistsPolicy),
        if_missing: Option<MissingPolicy>,
    ) -> Result<Word, ObjectError> {
        let (requested, default) = if_exists;
        let extends = matches!(
            requested,
            Some(ExistsPolicy::Append | ExistsPolicy::Overwrite)
        );
        let if_missing = if_missing.unwrap_or(if extends {
            MissingPolicy::Error
        } else {
            MissingPolicy::Create
        });
        let policy = requested.unwrap_or(default);
        if policy == ExistsPolicy::Rename {
            return self.writable_rename(ctx, runtime, kind, if_missing);
        }
        let existed = fs::metadata(self.path).is_ok();
        if !self.provide(ctx, if_missing)? {
            return Ok(Word::NIL);
        }
        if existed && policy == ExistsPolicy::Error {
            return Err(self.error(ctx, FileError::InvalidPath));
        }
        if existed && policy == ExistsPolicy::Nil {
            return Ok(Word::NIL);
        }
        let file = fs::OpenOptions::new()
            .read(kind == StreamKind::FileIo)
            .write(true)
            .truncate(policy == ExistsPolicy::Supersede)
            .open(self.path)
            .map_err(|error| self.os_error(ctx, &error))?;
        let interactive = file.is_terminal();
        let length = file
            .metadata()
            .map_err(|error| self.os_error(ctx, &error))?
            .len();
        let position = if policy == ExistsPolicy::Append {
            usize::try_from(length).map_err(|_| ObjectError::Layout)?
        } else {
            0
        };
        let spec = FileStreamSpec {
            position,
            interactive,
            file: Some(file),
            ..self.spec(kind)
        };
        make_file_stream(ctx, runtime, self.attributes, spec)
    }
}

fn is_default_keyword(ctx: &ThreadContext, word: Word) -> Result<bool, ObjectError> {
    Ok(matches!(classify_object(ctx, word), ObjectRef::Symbol(_))
        && symbol_text(ctx, word)? == "DEFAULT")
}

/// `FILE-LENGTH`, in elements of the stream.
pub fn file_length_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, 0)?;
    let Some(source) = attribute_source(ctx, stream)? else {
        return Ok(Word::fixnum(0));
    };
    if !matches!(classify_object(ctx, source.into()), ObjectRef::Stream(_)) {
        return Err(named_type_error(ctx, runtime, stream.into(), "FILE-STREAM"));
    }
    let state = stream_state(ctx, source)?;
    ensure_open(ctx, state)?;
    let length = match state_kind(ctx, state)? {
        StreamKind::FileOutput | StreamKind::FileIo => {
            file_byte_length(ctx, state)? / file_element(ctx, state)?.octets()
        }
        StreamKind::FileInput => {
            let octets = simple_vector_length(ctx, state)?.saturating_sub(FILE_DATA);
            octets / file_element(ctx, state)?.octets()
        }
        StreamKind::Data => simple_vector_length(ctx, state)?.saturating_sub(DATA),
        StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => {
            return Err(named_type_error(ctx, runtime, stream.into(), "FILE-STREAM"));
        }
    };
    Ok(Word::fixnum(
        i64::try_from(length).map_err(|_| ObjectError::Layout)?,
    ))
}

/// `(NCL-EXT::%STREAM-PATHNAME object)`: the pathname designator a file stream was opened on,
/// or NIL for any other object.
pub fn stream_pathname_adapter(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    if !matches!(classify_object(ctx, object), ObjectRef::Stream(_)) {
        return Ok(Word::NIL);
    }
    let stream = resolve(ctx, Stream::from_word(object))?;
    if is_gray(ctx, stream) {
        return Ok(Word::NIL);
    }
    let state = stream_state(ctx, stream)?;
    match opened_kind(ctx, state)? {
        StreamKind::FileInput | StreamKind::FileOutput | StreamKind::FileIo => {
            simple_vector_ref(ctx, state, FILE_PATHNAME)
        }
        StreamKind::Data
        | StreamKind::StringInput
        | StreamKind::StringOutput
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError
        | StreamKind::StandardTwoWay
        | StreamKind::Broadcast
        | StreamKind::TwoWay
        | StreamKind::Echo
        | StreamKind::Concatenated
        | StreamKind::Synonym => Ok(Word::NIL),
    }
}

pub fn file_string_length_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = stream_from_args(ctx, runtime, args, 0)?;
    let Some(stream) = attribute_source(ctx, stream)? else {
        return Ok(Word::fixnum(1));
    };
    if stream_external_format(ctx, stream)? != Word::NIL {
        return Err(ObjectError::TypeError);
    }
    let length = if let Some(code) = args.required(1)?.as_character() {
        char::from_u32(code)
            .ok_or(ObjectError::TypeError)?
            .len_utf8()
    } else {
        text(ctx, args.required(1)?)?.len()
    };
    Ok(Word::fixnum(
        i64::try_from(length).map_err(|_| ObjectError::Layout)?,
    ))
}
