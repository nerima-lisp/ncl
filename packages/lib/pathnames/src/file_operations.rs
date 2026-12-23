//! Filesystem builtins on pathname designators.

use std::path::PathBuf;


use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    FunctionDesignator, FunctionObject, Instance, LambdaList, LispError, Local, MultipleValues, ObjectError, ObjectRef,
    ObjectType, Parameter, ParameterType, Runtime, RustBuiltin, Scope, ThreadContext, Word,
    classify_object, make_string, slot_ref, with_root,
};

use crate::error::PathnameError;
use crate::keywords::keyword_arguments;
use crate::pathname::{
    base_directory, is_pathname, merge_paths, path_from_word, pathname_from_path,
    resolve_pathname, with_trailing_separator,
};
use crate::wild_operations::designator_components;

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

fn io_error(ctx: &mut ThreadContext, error: &std::io::Error, pathname: Word) -> ObjectError {
    let error = match error.kind() {
        std::io::ErrorKind::NotFound => PathnameError::NotFound { pathname },
        std::io::ErrorKind::PermissionDenied => PathnameError::PermissionDenied { pathname },
        _ => PathnameError::InvalidPath { pathname }, // check-added-lines: allow(wildcard) remaining filesystem errors are invalid paths
    };
    file_error(ctx, error)
}

fn rename_file(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let old = resolve_pathname(ctx, runtime, args.required(0)?)?;
    let old = match std::fs::canonicalize(old) {
        Ok(old) => old,
        Err(error) => return Err(io_error(ctx, &error, args.required(0)?)),
    };
    let new = merge_paths(path_from_word(ctx, runtime, args.required(1)?)?, &old);
    if let Err(error) = std::fs::rename(&old, &new) {
        return Err(io_error(ctx, &error, args.required(0)?));
    }
    let new_truename = match std::fs::canonicalize(&new) {
        Ok(new_truename) => new_truename,
        Err(error) => return Err(io_error(ctx, &error, args.required(1)?)),
    };
    let mut scope = Scope::new(ctx);
    let mut results = Vec::with_capacity(3);
    for path in &[&new, &old, &new_truename] {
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
    let pathname = if is_pathname(ctx, runtime, args.required(0)?)? {
        args.required(0)?
    } else {
        let path = path_from_word(ctx, runtime, args.required(0)?)?;
        pathname_from_path(ctx, runtime, &path)?
    };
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
    if designator_components(ctx, runtime, args.required(0)?)?.is_wild() {
        return Err(invalid_path(ctx, args.required(0)?));
    }
    let path = resolve_pathname(ctx, runtime, args.required(0)?)?;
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
