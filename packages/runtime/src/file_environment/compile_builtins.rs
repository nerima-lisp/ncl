use std::path::PathBuf;

use crate::load::{keyword_arguments, keyword_name, signal_file_failure};
use crate::{Runtime, RuntimeError, compile, file_environment};
use ncl_compiler_front::form::word_string;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FileError, FunctionObject, HeapRootedWord, LambdaList, LispError,
    MultipleValues, ObjectError, Parameter, ParameterType, Runtime as ObjectRuntime, ThreadContext,
    Word, with_heap_rooted_slice,
};

const INPUT_FILE: &[Parameter] = &[Parameter {
    name: BuiltinName::new("INPUT-FILE"),
    ty: ParameterType::Any,
}];
const OPTIONS: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};

pub fn register(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<(), ObjectError> {
    object
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("COMPILE-FILE")),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_rest(INPUT_FILE, OPTIONS),
                    convention: BuiltinConvention::Adapted,
                },
                compile_file_builtin,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )
        .map(|_| ())
}

/// The FASL path `:OUTPUT-FILE` asks for, merged with the input pathname: a
/// relative pathname is relative to the input's directory, and a directory
/// takes the input's name.
fn output_file(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    input: &std::path::Path,
) -> Result<PathBuf, ObjectError> {
    // :VERBOSE and :PRINT only control messages that NCL never writes.
    let [output, _verbose, _print, external_format] = keyword_arguments(
        ctx,
        object,
        args,
        ["OUTPUT-FILE", "VERBOSE", "PRINT", "EXTERNAL-FORMAT"],
    )?;
    if let Some(format) = external_format
        && keyword_name(ctx, object, format)?.as_deref() != Some("DEFAULT")
    {
        crate::native_error::signal_native_load_error(
            ctx,
            object,
            "unsupported source external format",
        )?;
        return Err(ObjectError::TypeError);
    }
    let default = input.with_extension("fasl");
    let Some(designator) = output.filter(|word| *word != Word::NIL) else {
        return Ok(default);
    };
    let namestring = written_namestring(ctx, object, designator)?;
    let requested = std::path::Path::new(&namestring);
    let mut merged = default.parent().map_or_else(PathBuf::new, PathBuf::from);
    merged.push(requested);
    // `Path::file_name` ignores a trailing separator, so test the text for one.
    let names_directory = namestring.is_empty() || namestring.ends_with('/');
    if names_directory || requested.file_name().is_none() {
        merged.push(default.file_name().ok_or(ObjectError::Layout)?);
    } else if merged.extension().is_none() {
        merged.set_extension("fasl");
    }
    Ok(merged)
}

/// The namestring of `designator` as written. `resolve_pathname` would merge a
/// relative one with `*DEFAULT-PATHNAME-DEFAULTS*` instead of the input file.
fn written_namestring(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    designator: Word,
) -> Result<String, ObjectError> {
    let function = object
        .function(ctx, "COMMON-LISP", "NAMESTRING")
        .ok_or(ObjectError::UndefinedFunction)?;
    FunctionObject::try_from(function)
        .and_then(|function| object.call_builtin(ctx, function, &[designator]))
        .and_then(|namestring| word_string(ctx, namestring).map_err(|_| ObjectError::TypeError))
}

fn compile_file_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = HeapRootedWord::new(ctx, args.required(0)?)?;
    let path = ncl_lib_pathnames::resolve_pathname(ctx, object, designator.get())?;
    let pathname = match file_environment::absolute_path(&path) {
        Ok(pathname) => pathname,
        Err(RuntimeError::Io { error, .. }) => return Err(signal_io_error(ctx, &error)),
        Err(_) => return Err(signal_file_error(ctx, FileError::InvalidPath)),
    };
    let truename = match std::fs::canonicalize(&pathname) {
        Ok(truename) => truename,
        Err(error) => return Err(signal_io_error(ctx, &error)),
    };
    let output_path = output_file(ctx, object, args, &pathname)?;
    let Some(pointer) = ctx.evaluator_runtime() else {
        return Err(ObjectError::Layout);
    };
    ncl_sys::with_opaque_mut(pointer, |runtime: &mut Runtime| {
        let compiled = file_environment::enter_compile_file(runtime, &pathname, &truename)
            .and_then(|()| {
                let compiled = compile::file_to(runtime, &pathname, &output_path);
                let restored = runtime.context.leave_progv();
                let value = compiled?;
                restored?;
                Ok(value)
            });
        let result = match compiled {
            Ok(_) => Ok(()),
            // Only the files COMPILE-FILE itself opens are reported as file errors.
            Err(RuntimeError::Io { error, .. }) => Err(signal_io_error(ctx, &error)),
            Err(error) => Err(signal_file_failure(
                ctx,
                object,
                runtime,
                &designator,
                error,
            )),
        };
        runtime.clear_pending_undefined_function_condition();
        result
    })?;
    let output_truename = match std::fs::canonicalize(&output_path) {
        Ok(path) => path,
        Err(error) => return Err(signal_io_error(ctx, &error)),
    };
    with_heap_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
        let output = roots.first().ok_or(ObjectError::Layout)?;
        output.set(ncl_lib_pathnames::from_host_path(
            ctx,
            object,
            &output_truename,
        )?);
        values.set(&[output.get(), Word::NIL, Word::NIL]);
        Ok(output.get())
    })
}

fn signal_io_error(ctx: &mut ThreadContext, error: &std::io::Error) -> ObjectError {
    signal_file_error(
        ctx,
        if error.kind() == std::io::ErrorKind::NotFound {
            FileError::NotFound
        } else {
            FileError::InvalidPath
        },
    )
}

const fn signal_file_error(ctx: &mut ThreadContext, error: FileError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::FileError(error));
    ObjectError::TypeError
}
