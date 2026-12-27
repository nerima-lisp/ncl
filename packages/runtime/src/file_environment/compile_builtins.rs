use std::path::{Path, PathBuf};

use super::signal::signal_file_error;
use crate::load::{keyword_arguments, keyword_name, signal_file_failure};
use crate::{Evaluation, RuntimeError, compile, evaluator::EvaluatorAccess, file_environment};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime as ObjectRuntime, ThreadContext, Word, with_heap_rooted_slice,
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
    // Not `resolve_pathname`: it would merge a relative one with
    // `*DEFAULT-PATHNAME-DEFAULTS*` instead of the input file.
    let requested = ncl_lib_pathnames::path_from_word(ctx, object, designator)?;
    let namestring = requested.to_string_lossy();
    let mut merged = default.parent().map_or_else(PathBuf::new, PathBuf::from);
    merged.push(&requested);
    // `Path::file_name` ignores a trailing separator, so test the text for one.
    let names_directory = namestring.is_empty() || namestring.ends_with('/');
    if names_directory || requested.file_name().is_none() {
        merged.push(default.file_name().ok_or(ObjectError::Layout)?);
    } else if merged.extension().is_none() {
        merged.set_extension("fasl");
    }
    Ok(merged)
}

/// Signal a `FILE-ERROR` about the output file `path`.
fn signal_output_failure(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    path: &Path,
) -> ObjectError {
    match ncl_lib_pathnames::from_host_path(ctx, object, path)
        .and_then(|pathname| HeapRootedWord::new(ctx, pathname))
    {
        Ok(pathname) => signal_file_error(ctx, object, &pathname),
        Err(error) => error,
    }
}

fn compile_file_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = HeapRootedWord::new(ctx, args.required(0)?)?;
    let path = ncl_lib_pathnames::resolve_pathname(ctx, object, designator.get())?;
    let Ok(pathname) = file_environment::absolute_path(&path) else {
        return Err(signal_file_error(ctx, object, &designator));
    };
    let Ok(truename) = std::fs::canonicalize(&pathname) else {
        return Err(signal_file_error(ctx, object, &designator));
    };
    let output_path = output_file(ctx, object, args, &pathname)?;
    let Some(access) = ctx.evaluator_access::<EvaluatorAccess>() else {
        return Err(ObjectError::Layout);
    };
    let deferred = {
        let runtime = &mut Evaluation {
            context: ctx,
            access: &access,
        };
        let compiled = file_environment::enter_compile_file(runtime, &pathname, &truename)
            .and_then(|()| {
                let (compiled, deferred) = runtime.track_deferred_errors(|runtime| {
                    compile::file_to(runtime, &pathname, &output_path)
                });
                let restored = runtime.context.leave_progv();
                compiled?;
                restored?;
                Ok(deferred)
            });
        let result = match compiled {
            Ok(deferred) => Ok(deferred),
            Err(RuntimeError::Io { path, .. }) if Path::new(&path) == output_path => {
                Err(signal_output_failure(runtime.context, object, &output_path))
            }
            Err(error) => Err(signal_file_failure(
                runtime.context,
                object,
                &access.evaluator,
                &designator,
                error,
            )),
        };
        runtime.clear_pending_undefined_function_condition();
        result
    }?;
    let Ok(output_truename) = std::fs::canonicalize(&output_path) else {
        return Err(signal_output_failure(ctx, object, &output_path));
    };
    with_heap_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
        let output = roots.first().ok_or(ObjectError::Layout)?;
        output.set(ncl_lib_pathnames::from_host_path(
            ctx,
            object,
            &output_truename,
        )?);
        let flag = if deferred { Word::TRUE } else { Word::NIL };
        values.set(&[output.get(), flag, flag]);
        Ok(output.get())
    })
}
