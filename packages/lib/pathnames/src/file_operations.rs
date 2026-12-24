//! Filesystem builtins on pathname designators.

use std::path::{Path, PathBuf};

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    FunctionDesignator, FunctionObject, Instance, LambdaList, LispError, Local, MultipleValues,
    ObjectError, ObjectRef, ObjectType, Parameter, ParameterType, Runtime, RustBuiltin, Scope,
    ThreadContext, Word, classify_object, make_string, slot_ref, with_root,
};

use crate::components::Components;
use crate::designator::pathname_from_designator;
use crate::error::PathnameError;
use crate::filesystem::{canonical_path, directory_syntax};
use crate::keywords::keyword_arguments;
use crate::named_file::resolve_file;
use crate::pathname::{
    base_directory, pathname_from_path, resolve_pathname, with_trailing_separator,
};
use crate::wild_operations::{components_pathname, designator_components, host_components};

pub const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const NONE: &[Parameter] = &[];
const PATHNAME: &[Parameter] = &[parameter("PATHNAME")];
const FILE_AND_NEW_NAME: &[Parameter] = &[parameter("FILESPEC"), parameter("NEW-NAME")];
const HOST: &[Parameter] = &[parameter("HOST")];
const OPTIONS: Parameter = parameter("OPTIONS");

fn file_error(ctx: &mut ThreadContext, error: PathnameError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::from(error));
    ObjectError::TypeError
}

pub fn invalid_path(ctx: &mut ThreadContext, pathname: Word) -> ObjectError {
    file_error(ctx, PathnameError::InvalidPath { pathname })
}

/// Signal the `FILE-ERROR` of a failed operation on the file `pathname` designates.
pub fn io_error(ctx: &mut ThreadContext, error: &std::io::Error, pathname: Word) -> ObjectError {
    let error = match error.kind() {
        std::io::ErrorKind::NotFound => PathnameError::NotFound { pathname },
        std::io::ErrorKind::PermissionDenied => PathnameError::PermissionDenied { pathname },
        _ => PathnameError::InvalidPath { pathname }, // check-added-lines: allow(wildcard) remaining filesystem errors are invalid paths
    };
    file_error(ctx, error)
}

/// What the new name of `source`, a path without a trailing separator, leaves unspecified.
///
/// A new name in directory syntax is the whole name of a renamed directory, which must not take the
/// old name as a file inside itself.
fn rename_defaults(source: &Path, new: &Components) -> Components {
    let defaults = Components::from_physical(&source.to_string_lossy(), None);
    if new.names_directory() && source.is_dir() {
        Components {
            name: None,
            kind: None,
            ..defaults
        }
    } else {
        defaults
    }
}

fn rename_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let old = resolve_file(ctx, runtime, args)?;
    let source = match std::fs::canonicalize(&old) {
        Ok(source) => source,
        Err(error) => return Err(io_error(ctx, &error, args.required(0)?)),
    };
    let old = directory_syntax(source.clone());
    let mut requested = args.required(1)?;
    let (new, path) = with_root(ctx, &mut requested, |ctx, requested| {
        let new = designator_components(ctx, runtime, requested.get())?;
        if new.is_wild() {
            return Err(invalid_path(ctx, requested.get()));
        }
        let defaults = rename_defaults(&source, &new);
        let new = new.merged_with(&defaults);
        let path = host_components(ctx, runtime, new.clone(), requested)?.physical_namestring();
        Ok((new, path))
    })?;
    if let Err(error) = std::fs::rename(&source, &path) {
        return Err(io_error(ctx, &error, args.required(0)?));
    }
    let new_truename = match canonical_path(Path::new(&path)) {
        Ok(new_truename) => new_truename,
        Err(error) => return Err(io_error(ctx, &error, args.required(1)?)),
    };
    let mut scope = Scope::new(ctx);
    let new = components_pathname(scope.context_mut(), runtime, &new, Word::NIL)?;
    let mut results = vec![scope.root::<Word>(Local::from_word(new))];
    for path in &[&old, &new_truename] {
        let pathname = pathname_from_path(scope.context_mut(), runtime, path)?;
        results.push(scope.root::<Word>(Local::from_word(pathname)));
    }
    let results = results
        .into_iter()
        .map(|result| scope.get(result).as_word())
        .collect::<Vec<_>>();
    values.set(&results);
    results.first().copied().ok_or(ObjectError::Layout)
}

/// Call the registered `WRITE-LINE` so verbose output follows `*STANDARD-OUTPUT*`.
fn write_line(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<(), ObjectError> {
    let line = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
    let mut line = line;
    with_root(ctx, &mut line, |ctx, line| {
        let function = runtime
            .function(ctx, "COMMON-LISP", "WRITE-LINE")
            .ok_or(ObjectError::UndefinedFunction)?;
        let designator = FunctionDesignator::Function(FunctionObject::try_from(function)?);
        let words = [line.get()];
        BuiltinFunctionCaller
            .call_function(
                ctx,
                runtime,
                designator,
                FunctionArguments::new(&words),
                &mut MultipleValues::new(),
            )
            .map(drop)
    })
}

fn ensure_directories_exist(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [verbose] = keyword_arguments(ctx, runtime, args, 1, ["VERBOSE"])?;
    let verbose = verbose.is_some_and(|verbose| verbose != Word::NIL);
    if designator_components(ctx, runtime, args.required(0)?)?.has_wild_directory() {
        return Err(invalid_path(ctx, args.required(0)?));
    }
    let directory = base_directory(&resolve_pathname(ctx, runtime, args.required(0)?)?);
    let created = !directory.is_dir();
    if created {
        if let Err(error) = std::fs::create_dir_all(&directory) {
            return Err(io_error(ctx, &error, args.required(0)?));
        }
        if verbose {
            write_line(
                ctx,
                runtime,
                &format!("Created directory {}", directory.display()),
            )?;
        }
    }
    let pathname = pathname_from_designator(ctx, runtime, args.required(0)?)?;
    values.set(&[pathname, if created { Word::TRUE } else { Word::NIL }]);
    Ok(pathname)
}

/// The login name the password database records for `uid`.
fn owner_name(passwd: &str, uid: u32) -> Option<&str> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let entry = fields.nth(1)?.parse::<u32>().ok()?;
        (entry == uid && !name.starts_with('#')).then_some(name)
    })
}

#[cfg(unix)]
fn file_owner(metadata: &std::fs::Metadata) -> Option<String> {
    use std::os::unix::fs::MetadataExt;

    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    owner_name(&passwd, metadata.uid()).map(str::to_owned)
}

#[cfg(not(unix))]
fn file_owner(_metadata: &std::fs::Metadata) -> Option<String> {
    None
}

fn file_author(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let path = resolve_file(ctx, runtime, args)?;
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => return Err(io_error(ctx, &error, args.required(0)?)),
    };
    file_owner(&metadata).map_or(Ok(Word::NIL), |owner| {
        make_string(ctx, runtime, &owner.chars().collect::<Vec<_>>())
    })
}

fn user_homedir_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) else {
        return Ok(Word::NIL);
    };
    let home = with_trailing_separator(PathBuf::from(home));
    pathname_from_path(ctx, runtime, &home)
}

fn file_error_pathname(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = args.required(0)?;
    if !matches!(classify_object(ctx, condition), ObjectRef::Instance(_)) {
        ctx.set_pending_lisp_error(LispError::TypeError {
            datum: condition,
            expected: ObjectType::Instance,
        });
        return Err(ObjectError::TypeError);
    }
    slot_ref(ctx, Instance::from_word(condition), 0)
}

/// Register a builtin of `arity` required parameters.
pub fn define_fixed(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    required: &'static [Parameter],
    arity: u8,
    callback: RustBuiltin,
) -> Result<(), ObjectError> {
    let builtin = Builtin {
        lambda_list: LambdaList::fixed(required),
        convention: BuiltinConvention::Direct(Arity::exact(arity)),
    };
    define(
        ctx,
        runtime,
        name,
        BuiltinImplementation::direct(builtin, callback),
    )
}

/// Register a builtin that takes optional or rest arguments.
pub fn define_variadic(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    lambda_list: LambdaList,
    callback: RustBuiltin,
) -> Result<(), ObjectError> {
    let builtin = Builtin {
        lambda_list,
        convention: BuiltinConvention::Adapted,
    };
    define(
        ctx,
        runtime,
        name,
        BuiltinImplementation::adapted(builtin, callback, |args| Ok(args.as_slice().to_vec())),
    )
}

fn define(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    implementation: BuiltinImplementation,
) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation,
        )
        .map(drop)
}

/// Register the builtins of this module.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let fixed: [(&str, &'static [Parameter], u8, RustBuiltin); 3] = [
        ("RENAME-FILE", FILE_AND_NEW_NAME, 2, rename_file),
        ("FILE-AUTHOR", PATHNAME, 1, file_author),
        ("FILE-ERROR-PATHNAME", PATHNAME, 1, file_error_pathname),
    ];
    for (name, required, arity, callback) in fixed {
        define_fixed(ctx, runtime, name, required, arity, callback)?;
    }
    define_variadic(
        ctx,
        runtime,
        "USER-HOMEDIR-PATHNAME",
        LambdaList::with_optional(NONE, HOST),
        user_homedir_pathname,
    )?;
    define_variadic(
        ctx,
        runtime,
        "ENSURE-DIRECTORIES-EXIST",
        LambdaList::with_rest(PATHNAME, OPTIONS),
        ensure_directories_exist,
    )
}

#[cfg(test)]
#[path = "tests_file_operations.rs"]
mod tests;
