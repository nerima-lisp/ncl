use std::path::Path;

use crate::evalwhen::TopLevelMode;
use crate::file_environment::signal::signal_file_error;
use crate::{Runtime, RuntimeError, compile, file_environment};
use ncl_compiler_front::form::word_string;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, ObjectRef,
    Parameter, ParameterType, Runtime as ObjectRuntime, ThreadContext, Word, classify_object,
    make_string, symbol_name, symbol_package,
};
use ncl_reader::{ReadOptions, Readtable, StringSource, read};
use ncl_readtables::Readtable as ObjectReadtable;

mod gray;
mod keywords;
pub mod limited;
mod modules;
mod read_options;
mod stream;
mod support;
#[cfg(test)]
#[path = "load/tests.rs"]
mod tests;
mod top_level;

pub use keywords::keyword_arguments;
pub use read_options::current_read_options;
use read_options::{apply_current_read_flags, common_lisp_variable_value};
pub use support::print_loaded_value;
use support::{host_architecture, in_package_name, write_standard_output};
use top_level::eval_top_level;

pub fn file(runtime: &mut Runtime, path: &Path) -> Result<Word, RuntimeError> {
    file_with_options(runtime, path, FileLoadOptions::default()).map_err(|error| match error {
        FileLoadError::Runtime(error) => error,
        FileLoadError::UnsupportedExternalFormat => {
            RuntimeError::Native("unsupported source external format".to_owned())
        }
    })
}

#[derive(Clone, Copy, Debug)]
struct FileLoadOptions {
    print_results: bool,
    verbose: bool,
    external_format_supported: bool,
}

impl Default for FileLoadOptions {
    fn default() -> Self {
        Self {
            print_results: false,
            verbose: false,
            external_format_supported: true,
        }
    }
}

#[derive(Debug)]
enum FileLoadError {
    Runtime(RuntimeError),
    UnsupportedExternalFormat,
}

impl From<RuntimeError> for FileLoadError {
    fn from(error: RuntimeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<ncl_objfile::ObjectError> for FileLoadError {
    fn from(error: ncl_objfile::ObjectError) -> Self {
        Self::Runtime(RuntimeError::from(error))
    }
}

fn file_with_options(
    runtime: &mut Runtime,
    path: &Path,
    options: FileLoadOptions,
) -> Result<Word, FileLoadError> {
    let pathname = file_environment::absolute_path(path)?;
    let truename = std::fs::canonicalize(&pathname).map_err(|error| RuntimeError::Io {
        path: pathname.display().to_string(),
        error,
    })?;
    file_environment::enter_load(runtime, &pathname, &truename)?;
    let result = (|| -> Result<Word, FileLoadError> {
        if options.verbose {
            write_standard_output(
                runtime,
                &format!("; Loading contents of file {}\n", pathname.display()),
            )?;
        }
        let value = file_contents(runtime, &pathname, options)?;
        if options.verbose {
            write_standard_output(
                runtime,
                &format!("; Finished loading {}\n", pathname.display()),
            )?;
        }
        Ok(value)
    })();
    let restored = runtime.context.leave_progv().map_err(RuntimeError::from);
    match (result, restored) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
        (Ok(value), Ok(())) => Ok(value),
    }
}

fn file_contents(
    runtime: &mut Runtime,
    path: &Path,
    options: FileLoadOptions,
) -> Result<Word, FileLoadError> {
    let bytes = limited::read_file(path).map_err(|error| RuntimeError::Io {
        path: path.display().to_string(),
        error,
    })?;
    if compile::is_fasl(&bytes) {
        let fasl = ncl_objfile::FaslReader::read(&bytes, host_architecture(), 0)?;
        let graph = compile::decode_payload(&fasl.sections.debug)?;
        return fasl_forms(runtime, graph, options.print_results).map_err(FileLoadError::from);
    }
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fasl"))
    {
        return Err(RuntimeError::Native("invalid FASL magic".to_owned()).into());
    }
    if !options.external_format_supported {
        return Err(FileLoadError::UnsupportedExternalFormat);
    }
    let source = String::from_utf8(bytes)
        .map_err(|_| RuntimeError::Native("source file is not valid UTF-8".to_owned()))?;
    source_forms_with_print(
        runtime,
        &source,
        TopLevelMode::Execute,
        options.print_results,
        true,
    )
    .map_err(FileLoadError::from)
}

#[derive(Debug)]
pub struct RuntimeLoadPort;

impl ncl_object::LoadPort for RuntimeLoadPort {
    fn load(
        &self,
        ctx: &mut ThreadContext,
        object: &ObjectRuntime,
        args: &BuiltinArgs<'_>,
        values: &mut MultipleValues,
    ) -> Result<Word, ObjectError> {
        let Some(pointer) = ctx.evaluator_runtime() else {
            return Err(ObjectError::Layout);
        };
        // The pointer is installed only around an active Runtime evaluation and
        // is cleared before that Runtime can be moved or dropped.
        ncl_sys::with_opaque_mut(pointer, |runtime: &mut Runtime| {
            load_with_runtime(ctx, object, runtime, args, values)
        })
    }

    fn load_gray_protocol(
        &self,
        ctx: &mut ThreadContext,
        object: &ObjectRuntime,
    ) -> Result<(), ObjectError> {
        let Some(pointer) = ctx.evaluator_runtime() else {
            return Err(ObjectError::Layout);
        };
        ncl_sys::with_opaque_mut(pointer, |runtime: &mut Runtime| {
            gray::load(ctx, object, runtime)
        })
    }
}

fn load_with_runtime(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    runtime: &mut Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if let Some(stream) = stream::source(ctx, args.required(0)?)? {
        let options = parse_load_options(ctx, object, args)?.1;
        return stream::load(ctx, object, runtime, &stream, options, values);
    }
    let pathname = HeapRootedWord::new(ctx, args.required(0)?)?;
    let path = ncl_lib_pathnames::resolve_pathname(ctx, object, pathname.get())?;
    let (if_missing, options) = parse_load_options(ctx, object, args)?;
    let result = file_with_options(runtime, &path, options);
    finish_file_load(ctx, object, runtime, &pathname, if_missing, values, result)
}

/// Raise the condition for a file that `LOAD` or `COMPILE-FILE` could not process.
pub fn signal_file_failure(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    runtime: &Runtime,
    pathname: &HeapRootedWord,
    error: RuntimeError,
) -> ObjectError {
    let mut values = MultipleValues::new();
    finish_file_load(
        ctx,
        object,
        runtime,
        pathname,
        true,
        &mut values,
        Err(FileLoadError::Runtime(error)),
    )
    .map_or_else(|error| error, |_| ObjectError::Layout)
}

fn finish_file_load(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    runtime: &Runtime,
    pathname: &HeapRootedWord,
    if_missing: bool,
    values: &mut MultipleValues,
    result: Result<Word, FileLoadError>,
) -> Result<Word, ObjectError> {
    match result {
        Ok(_) => {
            values.set(&[Word::TRUE]);
            Ok(Word::TRUE)
        }
        Err(FileLoadError::UnsupportedExternalFormat) => {
            signal_load_error(ctx, object, "unsupported source external format")
        }
        Err(FileLoadError::Runtime(RuntimeError::Io { error, .. }))
            if error.kind() == std::io::ErrorKind::NotFound && !if_missing =>
        {
            values.set(&[Word::NIL]);
            Ok(Word::NIL)
        }
        Err(FileLoadError::Runtime(RuntimeError::Io { .. })) => {
            Err(signal_file_error(ctx, object, pathname))
        }
        Err(FileLoadError::Runtime(RuntimeError::Read(ncl_reader::ReadError::UnexpectedEof))) => {
            ctx.set_pending_lisp_error(LispError::EndOfFile);
            Err(ObjectError::TypeError)
        }
        Err(FileLoadError::Runtime(RuntimeError::Read(ncl_reader::ReadError::Object(error)))) => {
            Err(error)
        }
        Err(FileLoadError::Runtime(RuntimeError::Read(error))) => {
            let diagnostic =
                make_string(ctx, object, &error.to_string().chars().collect::<Vec<_>>())?;
            let diagnostic = HeapRootedWord::new(ctx, diagnostic)?;
            // LOAD has no Lisp stream for slot 0; slot 1 retains the reader diagnostic.
            let condition = ncl_conditions::make_typed_condition(
                ctx,
                object,
                ncl_conditions::ConditionIdentifier::ReaderError,
                &[
                    ncl_conditions::ConditionSlotValue::from_word(Word::NIL),
                    ncl_conditions::ConditionSlotValue::from_word(diagnostic.get()),
                ],
            )
            .map_err(condition_error_to_object_error)?;
            ctx.set_pending_condition(condition.as_word());
            Err(ObjectError::TypeError)
        }
        Err(FileLoadError::Runtime(RuntimeError::Native(message))) => {
            signal_load_error(ctx, object, &message)
        }
        Err(FileLoadError::Runtime(
            error @ (RuntimeError::Code(_) | RuntimeError::SafepointMap(_)),
        )) => signal_load_error(ctx, object, &error.to_string()),
        Err(FileLoadError::Runtime(
            error @ (RuntimeError::Object(_)
            | RuntimeError::Front(ncl_compiler_front::FrontError::Object(_))
            | RuntimeError::UndefinedFunction { .. }
            | RuntimeError::NativeFailure { .. }
            | RuntimeError::PendingCondition { .. }),
        )) => Err(crate::native_error::runtime_error_to_object_error(
            ctx,
            object,
            error,
            runtime.pending_undefined_function_condition(),
        )),
        Err(FileLoadError::Runtime(RuntimeError::Front(error))) if error.is_syntax_error() => {
            Err(crate::native_error::runtime_error_to_object_error(
                ctx,
                object,
                RuntimeError::Front(error),
                None,
            ))
        }
        Err(FileLoadError::Runtime(error @ (RuntimeError::Front(_) | RuntimeError::Lower(_)))) => {
            signal_load_error(ctx, object, &error.to_string())
        }
    }
}

fn signal_load_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    message: &str,
) -> Result<Word, ObjectError> {
    crate::native_error::signal_native_load_error(ctx, object, message)?;
    Err(ObjectError::TypeError)
}

pub const fn condition_error_to_object_error(error: ncl_conditions::ConditionError) -> ObjectError {
    match error {
        ncl_conditions::ConditionError::Object(error) => error,
        // check-added-lines: allow(wildcard) ConditionError is non-exhaustive.
        _ => ObjectError::Layout,
    }
}

/// The `:IF-DOES-NOT-EXIST` flag and the options shared by file and stream loads.
fn parse_load_options(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
) -> Result<(bool, FileLoadOptions), ObjectError> {
    let [verbose, print, if_missing, external_format] = keyword_arguments(
        ctx,
        object,
        args,
        ["VERBOSE", "PRINT", "IF-DOES-NOT-EXIST", "EXTERNAL-FORMAT"],
    )?;
    let if_missing = if_missing != Some(Word::NIL);
    let external_format_supported = match external_format {
        Some(value) => keyword_name(ctx, object, value)?.as_deref() == Some("DEFAULT"),
        None => true,
    };
    let verbose = verbose.map(|value| value != Word::NIL);
    let print = print.map(|value| value != Word::NIL);
    let print_results = match print {
        Some(print) => print,
        None => common_lisp_variable_value(ctx, object, "*LOAD-PRINT*")? != Word::NIL,
    };
    let verbose = match verbose {
        Some(verbose) => verbose,
        None => common_lisp_variable_value(ctx, object, "*LOAD-VERBOSE*")? != Word::NIL,
    };
    Ok((
        if_missing,
        FileLoadOptions {
            print_results,
            verbose,
            external_format_supported,
        },
    ))
}

pub fn keyword_name(
    ctx: &ThreadContext,
    runtime: &ObjectRuntime,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    let ObjectRef::Symbol(_) = classify_object(ctx, word) else {
        return Ok(None);
    };
    let Some(keyword) = runtime.find_package(ctx, "KEYWORD") else {
        return Ok(None);
    };
    if symbol_package(ctx, word)? != keyword {
        return Ok(None);
    }
    Ok(Some(
        word_string(ctx, symbol_name(ctx, word)?).map_err(|_| ObjectError::TypeError)?,
    ))
}

const LOAD_PATH: &[Parameter] = &[Parameter {
    name: BuiltinName::new("FILESPEC"),
    ty: ParameterType::Any,
}];
const LOAD_REST: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};

pub fn register_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
) -> Result<(), ObjectError> {
    object.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("LOAD")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(LOAD_PATH, LOAD_REST),
                convention: BuiltinConvention::Adapted,
            },
            load_builtin,
            |args| Ok(args.as_slice().to_vec()),
        )
        .with_nested_evaluation(),
    )?;
    modules::register(ctx, object)
}

fn load_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    object.load_port(ctx, args, values)
}

pub fn source_forms(runtime: &mut Runtime, source: &str) -> Result<Word, RuntimeError> {
    source_forms_with_print(runtime, source, TopLevelMode::Execute, false, false)
}

pub fn source_forms_with_mode(
    runtime: &mut Runtime,
    source: &str,
    mode: TopLevelMode,
) -> Result<Word, RuntimeError> {
    source_forms_with_print(runtime, source, mode, false, true)
}

fn source_forms_with_print(
    runtime: &mut Runtime,
    source: &str,
    mode: TopLevelMode,
    print_results: bool,
    use_dynamic_reader: bool,
) -> Result<Word, RuntimeError> {
    source_forms_inner(
        runtime,
        source,
        mode,
        print_results,
        use_dynamic_reader,
        None,
    )
}

pub(crate) fn source_forms_with_capture(
    runtime: &mut Runtime,
    source: &str,
    mode: TopLevelMode,
    capture: &mut compile::graph::Capture,
) -> Result<Word, RuntimeError> {
    source_forms_inner(runtime, source, mode, false, true, Some(capture))
}

fn source_forms_inner(
    runtime: &mut Runtime,
    source: &str,
    mode: TopLevelMode,
    print_results: bool,
    use_dynamic_reader: bool,
    mut capture: Option<&mut compile::graph::Capture>,
) -> Result<Word, RuntimeError> {
    let mut input = StringSource::new(source);
    let mut options = None;
    let result_root = HeapRootedWord::new(&runtime.context, Word::NIL)?;

    // Read one form, evaluate it, then read the next: package markers such as
    // `cl-bench:` only resolve once a preceding `defpackage`/`in-package` in
    // this same file has run, so the two steps must interleave rather than
    // reading every form up front.
    let loaded = (|| {
        loop {
            let mut current_options = if use_dynamic_reader {
                current_read_options(runtime, options.take())?
            } else {
                match options.take() {
                    Some(options) => options,
                    None => ReadOptions::standard(&mut runtime.context, &runtime.object)?,
                }
            };
            if !use_dynamic_reader {
                let readtable_root = HeapRootedWord::new(
                    &runtime.context,
                    current_options.readtable().object().as_word(),
                )?;
                apply_current_read_flags(runtime, &mut current_options)?;
                current_options.set_readtable(Readtable::from_object(ObjectReadtable::from_word(
                    readtable_root.get(),
                )));
            }
            let Some(form) = read(
                &mut runtime.context,
                &runtime.object,
                &mut input,
                &current_options,
            )?
            else {
                break;
            };
            let form = HeapRootedWord::new(&runtime.context, form)?;
            if let Some(capture) = capture.as_deref_mut() {
                let readtable = HeapRootedWord::new(
                    &runtime.context,
                    current_options.readtable().object().as_word(),
                )?;
                capture.form(runtime, form.get())?;
                current_options.set_readtable(Readtable::from_object(ObjectReadtable::from_word(
                    readtable.get(),
                )));
            }
            let package = if use_dynamic_reader {
                None
            } else {
                in_package_name(&runtime.context, form.get())?
            };
            result_root.set(eval_top_level(
                runtime,
                &mut current_options,
                form.get(),
                mode,
            )?);
            if let Some(package) = package {
                current_options.set_current_package(package)?;
            }
            if print_results {
                print_loaded_value(runtime, result_root.get())?;
            }
            options = Some(current_options);
        }
        Ok(result_root.get())
    })();
    result_root
        .release()
        .map_err(|_| RuntimeError::Native("load: result root stack corrupted".to_owned()))?;
    loaded
}

fn fasl_forms(
    runtime: &mut Runtime,
    graph: compile::graph::Graph,
    print_results: bool,
) -> Result<Word, RuntimeError> {
    let mut restore = compile::graph::Restore::new(runtime, graph)?;
    let forms = restore.forms().to_vec();
    let result = HeapRootedWord::new(&runtime.context, Word::NIL)?;
    for id in forms {
        let form = restore.form(runtime, id)?;
        let form = HeapRootedWord::new(&runtime.context, form)?;
        let mut current_options = current_read_options(runtime, None)?;
        result.set(eval_top_level(
            runtime,
            &mut current_options,
            form.get(),
            TopLevelMode::LoadFasl {
                compile_time_too: false,
            },
        )?);
        if print_results {
            print_loaded_value(runtime, result.get())?;
        }
    }
    Ok(result.get())
}
