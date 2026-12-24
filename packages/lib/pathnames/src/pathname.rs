use std::path::{Path, PathBuf};

use ncl_object::{
    BuiltinArgs, Instance, MultipleValues, ObjectError, ObjectRef, Package, Runtime, Scope,
    ThreadContext, Word, bignum_sign, classify_object, make_string, slot_ref, string_length,
    string_ref, symbol_name, symbol_package, symbol_value, with_root,
};

use crate::components::Components;
use crate::designator::{Designated, pathname_from_designator, read, string_text};
use crate::wild_operations::{components_pathname, designator_components, host_components};

#[path = "pathname/construct.rs"]
mod construct;

pub use construct::{common_case_to_local, make_pathname_builtin};

/// The `PATHNAME` slot that is true when the namestring ends in a type without a name.
pub const TYPE_ONLY_SLOT: usize = 2;

/// Convert a host path to a Lisp `PATHNAME` instance.
///
/// # Errors
///
/// Returns an error if the runtime has no `PATHNAME` class or cannot allocate the instance.
pub fn from_host_path(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    path: &Path,
) -> Result<Word, ObjectError> {
    pathname_from_path(ctx, runtime, path)
}

/// Resolve a string or `PATHNAME` instance against the current pathname defaults.
///
/// # Errors
///
/// Returns an error if the designator or current pathname defaults are invalid.
pub fn resolve_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
) -> Result<PathBuf, ObjectError> {
    let path = path_from_word(ctx, runtime, designator)?;
    if path.is_absolute() {
        return Ok(path);
    }
    let defaults = default_pathname(ctx, runtime)?;
    Ok(merge_paths(path, &defaults))
}

fn pathname_class(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    runtime.class(ctx, "PATHNAME").ok_or(ObjectError::Layout)
}

pub fn pathname_from_path(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    path: &Path,
) -> Result<Word, ObjectError> {
    pathname_from_path_with_version(ctx, runtime, path, Word::NIL)
}

pub fn pathname_from_path_with_version(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    path: &Path,
    version: Word,
) -> Result<Word, ObjectError> {
    pathname_instance(ctx, runtime, &path.to_string_lossy(), version, false)
}

/// Build a `PATHNAME` from host components.
pub fn pathname_from_components(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    components: &Components,
    version: Word,
) -> Result<Word, ObjectError> {
    pathname_instance(
        ctx,
        runtime,
        &components.physical_namestring(),
        version,
        components.is_type_only(),
    )
}

fn pathname_instance(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    namestring: &str,
    version: Word,
    type_only: bool,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let version = scope.root::<Word>(ncl_object::Local::from_word(version));
    let namestring = scope.make_string(runtime, &namestring.chars().collect::<Vec<_>>())?;
    let class = pathname_class(scope.context_mut(), runtime)?;
    let slots = [
        scope.get(namestring).as_word(),
        scope.get(version).as_word(),
        if type_only { Word::TRUE } else { Word::NIL },
    ];
    ncl_clos::make_instance(scope.context_mut(), runtime, class, &slots)
}

/// The path on the host file system that a pathname designator names, as written.
///
/// A logical pathname names the path its translations give, and a file stream the pathname it was
/// opened on.
///
/// # Errors
/// Signals `TYPE-ERROR` for an object that designates no pathname, and `FILE-ERROR` for a logical
/// pathname without a translation.
pub fn path_from_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<PathBuf, ObjectError> {
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        match read(ctx, runtime, word.get())? {
            Designated::Host { text, .. } => Ok(PathBuf::from(text)),
            Designated::Logical(text) => {
                let components = Components::from_logical_namestring(&text)?;
                let components = host_components(ctx, runtime, components, word)?;
                Ok(PathBuf::from(components.physical_namestring()))
            }
        }
    })
}

/// The version of a designator. A host namestring has none.
pub fn pathname_version_from_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Word, ObjectError> {
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        if string_text(ctx, word.get())?.is_some()
            && matches!(read(ctx, runtime, word.get())?, Designated::Host { .. })
        {
            return Ok(Word::NIL);
        }
        let pathname = pathname_from_designator(ctx, runtime, word.get())?;
        slot_ref(ctx, Instance::from_word(pathname), 1)
    })
}

pub fn valid_pathname_version(
    ctx: &ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Word, ObjectError> {
    if word == Word::NIL {
        return Ok(word);
    }

    match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) if value >= 0 => Ok(word),
        ObjectRef::Bignum(value) if !bignum_sign(ctx, ncl_object::Bignum::from_word(value))? => {
            Ok(word)
        }
        ObjectRef::Symbol(_) => match keyword_name(ctx, runtime, word)?.as_deref() {
            Some("WILD" | "UNSPECIFIC" | "NEWEST") => Ok(word),
            _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported pathname versions
        },
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported pathname version objects
    }
}

pub fn string_to_rust(ctx: &ThreadContext, word: Word) -> Result<String, ObjectError> {
    let length = string_length(ctx, word)?;
    let mut value = String::with_capacity(length);
    for index in 0..length {
        value.push(string_ref(ctx, word, index)?);
    }
    Ok(value)
}

fn string_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: &str,
) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
}

pub fn current_default_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let mut package = package;
    with_root(ctx, &mut package, |ctx, package| {
        let (symbol, _) = Package::from_word(package.get()).intern(
            ctx,
            runtime,
            "*DEFAULT-PATHNAME-DEFAULTS*",
        )?;
        symbol_value(ctx, symbol)
    })
}

pub fn keyword_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let mut package = package;
    with_root(ctx, &mut package, |ctx, package| {
        let (symbol, _) = Package::from_word(package.get()).intern(ctx, runtime, name)?;
        Ok(symbol)
    })
}

pub fn current_directory() -> Result<PathBuf, ObjectError> {
    std::env::current_dir().map_err(|_| ObjectError::Layout)
}

pub fn default_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<PathBuf, ObjectError> {
    let value = current_default_word(ctx, runtime)?;
    if value == Word::NIL {
        return Ok(with_trailing_separator(current_directory()?));
    }
    path_from_word(ctx, runtime, value)
}

/// The directory part of `path`, which is empty when `path` has none.
pub fn base_directory(path: &Path) -> PathBuf {
    if path.to_string_lossy().ends_with(std::path::MAIN_SEPARATOR) {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

pub fn merge_paths(path: PathBuf, defaults: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return defaults.to_path_buf();
    }
    let inherits_type =
        path.extension().is_none() && !path.to_string_lossy().ends_with(std::path::MAIN_SEPARATOR);
    let merged = if path.is_absolute() {
        path
    } else {
        base_directory(defaults).join(path)
    };
    if inherits_type && let Some(extension) = defaults.extension() {
        return merged.with_extension(extension);
    }
    merged
}

pub fn with_trailing_separator(path: PathBuf) -> PathBuf {
    if path.to_string_lossy().ends_with(std::path::MAIN_SEPARATOR) {
        path
    } else {
        PathBuf::from(format!(
            "{}{sep}",
            path.display(),
            sep = std::path::MAIN_SEPARATOR
        ))
    }
}

pub fn keyword_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    let Some(keyword) = runtime.find_package(ctx, "KEYWORD") else {
        return Ok(None);
    };
    if symbol_package(ctx, word)? != keyword {
        return Ok(None);
    }
    Ok(Some(string_to_rust(ctx, symbol_name(ctx, word)?)?))
}

/// Whether `word` is a physical or logical `PATHNAME` instance.
pub fn is_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<bool, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Instance(_)) {
        return Ok(false);
    }
    let mut word = word;
    with_root(ctx, &mut word, |ctx, word| {
        if crate::logical::is_logical_pathname(ctx, runtime, word.get())? {
            return Ok(true);
        }
        let class = pathname_class(ctx, runtime)?;
        let instance = ncl_object::Instance::from_word(word.get());
        Ok(ncl_object::instance_class(ctx, instance)? == class)
    })
}

pub fn pathname_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    pathname_from_designator(ctx, runtime, args.required(0)?)
}

pub fn pathnamep_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(if is_pathname(ctx, runtime, args.required(0)?)? {
        Word::TRUE
    } else {
        Word::NIL
    })
}

pub fn merge_pathnames_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let path_word = scope.root::<Word>(ncl_object::Local::from_word(args.required(0)?));
    let defaults_word = if let Some(word) = args.get(1) {
        word
    } else {
        current_default_word(scope.context_mut(), runtime)?
    };
    let defaults_word = scope.root::<Word>(ncl_object::Local::from_word(defaults_word));
    let path_word_value = scope.get(path_word).as_word();
    let path = designator_components(scope.context_mut(), runtime, path_word_value)?;
    let defaults_word_value = scope.get(defaults_word).as_word();
    let defaults = if defaults_word_value == Word::NIL {
        let defaults = default_pathname(scope.context_mut(), runtime)?;
        Components::from_physical(&defaults.to_string_lossy(), None)
    } else {
        default_components(scope.context_mut(), runtime, defaults_word_value, &path)?
    };
    let path_word_value = scope.get(path_word).as_word();
    let path_version =
        pathname_version_from_designator(scope.context_mut(), runtime, path_word_value)?;
    let path_version = scope.root::<Word>(ncl_object::Local::from_word(path_version));
    let defaults_word_value = scope.get(defaults_word).as_word();
    let defaults_version = if defaults_word_value == Word::NIL {
        Word::NIL
    } else {
        pathname_version_from_designator(scope.context_mut(), runtime, defaults_word_value)?
    };
    let defaults_version = scope.root::<Word>(ncl_object::Local::from_word(defaults_version));
    let requested_version = if let Some(word) = args.get(2) {
        valid_pathname_version(scope.context(), runtime, word)?
    } else {
        keyword_word(scope.context_mut(), runtime, "NEWEST")?
    };
    let requested_version = scope.root::<Word>(ncl_object::Local::from_word(requested_version));
    let version = if scope.get(path_version).as_word() != Word::NIL {
        scope.get(path_version).as_word()
    } else if path.name.is_none() && scope.get(defaults_version).as_word() != Word::NIL {
        scope.get(defaults_version).as_word()
    } else {
        scope.get(requested_version).as_word()
    };
    components_pathname(
        scope.context_mut(),
        runtime,
        &path.merged_with(&defaults),
        version,
    )
}

/// The components of the defaults of a merge, on the host file system unless `path` is logical.
fn default_components(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    defaults: Word,
    path: &Components,
) -> Result<Components, ObjectError> {
    let mut defaults = defaults;
    with_root(ctx, &mut defaults, |ctx, defaults| {
        let components = designator_components(ctx, runtime, defaults.get())?;
        if path.host.is_some() {
            Ok(components)
        } else {
            host_components(ctx, runtime, components, defaults)
        }
    })
}

pub fn pathname_version_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    pathname_version_from_designator(ctx, runtime, args.required(0)?)
}

/// Convert a pathname designator to its namestring.
///
/// # Errors
/// Returns an error when the designator is invalid or allocation fails.
pub fn namestring_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    match read(ctx, runtime, args.required(0)?)? {
        Designated::Host { text, .. } | Designated::Logical(text) => {
            string_word(ctx, runtime, &text)
        }
    }
}

pub fn compile_file_pathname_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut path = resolve_pathname(ctx, runtime, args.required(0)?)?;
    path.set_extension("fasl");
    pathname_from_path(ctx, runtime, &path)
}

/// `USER-HOMEDIR-PATHNAME`. Host file systems have no host component, so the
/// optional `host` argument does not select a different directory.
pub fn user_homedir_pathname_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let home = std::env::home_dir().ok_or(ObjectError::Layout)?;
    pathname_from_path(ctx, runtime, &with_trailing_separator(home))
}

pub fn path_name(path: &Path) -> Option<String> {
    let namestring = path.to_string_lossy();
    if namestring.ends_with(std::path::MAIN_SEPARATOR) {
        return None;
    }
    let filename = path.file_name()?.to_string_lossy();
    Some(match path.extension() {
        Some(extension) => {
            let extension = extension.to_string_lossy();
            filename
                .strip_suffix(&format!(".{extension}"))
                .unwrap_or(&filename)
                .to_owned()
        }
        None => filename.into_owned(),
    })
}

pub fn path_type(path: &Path) -> Option<String> {
    let namestring = path.to_string_lossy();
    if namestring.ends_with(std::path::MAIN_SEPARATOR) {
        return None;
    }
    path.extension()
        .map(|extension| extension.to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "pathname/tests_pathname.rs"]
mod tests;
