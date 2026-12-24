//! Component accessors for physical and logical pathname designators.

use std::path::Path;

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, make_string,
};

use crate::designator::{Designated, read};
use crate::filesystem::directory_list;
use crate::keywords::keyword_arguments;
use crate::pathname::{common_case_to_local, keyword_name, keyword_word, path_name, path_type};

/// The namestring of a designator, split at the boundaries every accessor needs.
struct Parts {
    logical_host: Option<String>,
    directory: String,
    file: String,
    type_only: bool,
}

impl Parts {
    fn read(ctx: &mut ThreadContext, runtime: &Runtime, word: Word) -> Result<Self, ObjectError> {
        match read(ctx, runtime, word)? {
            Designated::Logical(text) => {
                let (host, body) = text.split_once(':').ok_or(ObjectError::Layout)?;
                let (directory, file) = split_after_last(body, ';');
                Ok(Self {
                    logical_host: Some(host.to_ascii_uppercase()),
                    directory,
                    file,
                    type_only: false,
                })
            }
            Designated::Host { text, type_only } => {
                let (directory, file) = split_after_last(&text, std::path::MAIN_SEPARATOR);
                Ok(Self {
                    logical_host: None,
                    directory,
                    file,
                    type_only,
                })
            }
        }
    }

    /// Logical pathname words are stored in the customary case, so `:COMMON` keeps them.
    const fn converts_case(&self, common: bool) -> bool {
        common && self.logical_host.is_none()
    }

    fn name_and_type(&self) -> (Option<String>, Option<String>) {
        if self.logical_host.is_some() {
            let mut fields = self.file.split('.');
            let name = fields.next().filter(|name| !name.is_empty());
            let kind = fields.next();
            return (name.map(str::to_owned), kind.map(str::to_owned));
        }
        if self.type_only {
            return (None, self.file.strip_prefix('.').map(str::to_owned));
        }
        let file = Path::new(&self.file);
        (path_name(file), path_type(file))
    }
}

fn split_after_last(text: &str, separator: char) -> (String, String) {
    text.rsplit_once(separator).map_or_else(
        || (String::new(), text.to_owned()),
        |(head, tail)| (format!("{head}{separator}"), tail.to_owned()),
    )
}

/// Parse `&key case` and return whether `:COMMON` was requested.
fn common_case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<bool, ObjectError> {
    let [case] = keyword_arguments(ctx, runtime, args, 1, ["CASE"])?;
    let Some(case) = case else {
        return Ok(false);
    };
    match keyword_name(ctx, runtime, case)?.as_deref() {
        Some("LOCAL") => Ok(false),
        Some("COMMON") => Ok(true),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported CASE values
    }
}

fn string_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: &str,
) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
}

fn component_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    component: Option<String>,
    common: bool,
) -> Result<Word, ObjectError> {
    match component {
        None => Ok(Word::NIL),
        Some(component) if component == "*" => keyword_word(ctx, runtime, "WILD"),
        Some(component) => string_word(ctx, runtime, &common_case_to_local(component, common)),
    }
}

pub fn pathname_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let common = common_case(ctx, runtime, args)?;
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    let common = parts.converts_case(common);
    let (name, _) = parts.name_and_type();
    component_word(ctx, runtime, name, common)
}

pub fn pathname_type_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let common = common_case(ctx, runtime, args)?;
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    let common = parts.converts_case(common);
    let (_, kind) = parts.name_and_type();
    component_word(ctx, runtime, kind, common)
}

pub fn pathname_directory_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let common = common_case(ctx, runtime, args)?;
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    let common = parts.converts_case(common);
    let logical = parts.logical_host.is_some();
    let directory = if logical {
        let separator = std::path::MAIN_SEPARATOR.to_string();
        parts.directory.strip_prefix(';').map_or_else(
            || format!("{separator}{}", parts.directory.replace(';', &separator)),
            |relative| relative.replace(';', &separator),
        )
    } else {
        parts.directory
    };
    if directory.is_empty() && !logical {
        return Ok(Word::NIL);
    }
    directory_list(ctx, runtime, Path::new(&directory), common)
}

pub fn pathname_host_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let common = common_case(ctx, runtime, args)?;
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    let common = parts.converts_case(common);
    component_word(ctx, runtime, parts.logical_host, common)
}

pub fn pathname_device_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    common_case(ctx, runtime, args)?;
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    if parts.logical_host.is_some() {
        return keyword_word(ctx, runtime, "UNSPECIFIC");
    }
    Ok(Word::NIL)
}

pub fn host_namestring_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    component_word(ctx, runtime, parts.logical_host, false)
}

pub fn directory_namestring_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    string_word(ctx, runtime, &parts.directory)
}

pub fn file_namestring_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = Parts::read(ctx, runtime, args.required(0)?)?;
    string_word(ctx, runtime, &parts.file)
}
