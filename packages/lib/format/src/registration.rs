use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues, ObjectError,
    ObjectRef, Parameter, ParameterType, Runtime, SizeLimit, ThreadContext, Word, car, cdr,
    classify_object, make_string, string_length, string_ref, symbol_name, symbol_value, with_root,
};
use ncl_printer::{IndependentOutput, StringSink, records_layout, write_layout};

use crate::control::{apply_captured, apply_to_stream};
use crate::executor::{FormatOutput, execute_recorded, run};
use crate::{FormatControl, FormatError, FormatErrorKind, execute, parse};

mod errors;

use errors::{format_error_to_object_error, stream_write_error_to_object_error};

const DESTINATION: Parameter = Parameter {
    name: BuiltinName::new("DESTINATION"),
    ty: ParameterType::Any,
};
const CONTROL: Parameter = Parameter {
    name: BuiltinName::new("CONTROL"),
    ty: ParameterType::Any,
};
const STREAM: Parameter = Parameter {
    name: BuiltinName::new("STREAM"),
    ty: ParameterType::Any,
};
const ARGUMENTS: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENTS"),
    ty: ParameterType::List,
};
const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};

/// Register the Common Lisp FORMAT builtin and the runtime half of FORMATTER.
///
/// # Errors
///
/// Returns an object error when the builtin cannot be installed or FORMAT's
/// destination/control arguments are invalid.
pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    ctx.ensure_standard_packages(runtime)?;
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("FORMAT")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(&[DESTINATION, CONTROL], ARGUMENT),
                convention: BuiltinConvention::Adapted,
            },
            format_builtin,
            pass_arguments,
        ),
    )?;
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("%FORMATTER")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::fixed(&[STREAM, CONTROL, ARGUMENTS]),
                convention: BuiltinConvention::Adapted,
            },
            formatter_builtin,
            pass_arguments,
        ),
    )?;
    Ok(())
}

fn pass_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect()
}

fn format_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut destination = args.required(0)?;
    let mut format_control = args.required(1)?;
    let arguments = (2..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect::<Result<Vec<_>, _>>()?;

    with_root(ctx, &mut destination, |ctx, destination| {
        with_root(ctx, &mut format_control, |ctx, format_control| {
            ncl_object::with_rooted_slice(ctx, &arguments, |ctx, arguments| {
                if matches!(
                    classify_object(ctx, *format_control),
                    ObjectRef::Function(_) | ObjectRef::Closure(_)
                ) {
                    return format_with_function(
                        ctx,
                        runtime,
                        *destination,
                        *format_control,
                        arguments,
                    );
                }
                let control = string_value(ctx, *format_control)?;
                if *destination == Word::NIL {
                    let _independent = IndependentOutput::enter(None);
                    let source = (control.as_str(), *format_control);
                    let (output, _) = render(ctx, runtime, source, arguments, None, execute_text)?;
                    return make_string(ctx, runtime, &output.chars().collect::<Vec<_>>());
                }
                let stream = output_stream(ctx, runtime, *destination)?;
                format_to_stream(ctx, runtime, &control, *format_control, arguments, stream)?;
                Ok(Word::NIL)
            })
        })
    })
}

fn format_with_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    destination: Word,
    function: Word,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    if destination == Word::NIL {
        let _independent = IndependentOutput::enter(None);
        let (output, _) = apply_captured(ctx, runtime, function, arguments, false)?;
        return make_string(ctx, runtime, output.characters());
    }
    let stream = output_stream(ctx, runtime, destination)?;
    apply_to_stream(ctx, runtime, function, stream, arguments)?;
    Ok(Word::NIL)
}

/// The function built by FORMATTER: run the control string on `arguments`,
/// write to `stream`, and return the tail of arguments left unconsumed.
fn formatter_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut stream = args.required(0)?;
    let mut format_control = args.required(1)?;
    let mut list = args.required(2)?;
    with_root(ctx, &mut stream, |ctx, stream| {
        with_root(ctx, &mut format_control, |ctx, format_control| {
            with_root(ctx, &mut list, |ctx, list| {
                let mut arguments = Vec::new();
                let mut cursor = *list;
                while cursor != Word::NIL {
                    arguments.push(car(ctx, cursor)?);
                    cursor = cdr(ctx, cursor)?;
                }
                let control = string_value(ctx, *format_control)?;
                let target = output_stream(ctx, runtime, *stream)?;
                let consumed = ncl_object::with_rooted_slice(ctx, &arguments, |ctx, arguments| {
                    format_to_stream(ctx, runtime, &control, *format_control, arguments, target)
                })?;
                let mut tail = *list;
                for _ in 0..consumed {
                    tail = cdr(ctx, tail)?;
                }
                Ok(tail)
            })
        })
    })
}

/// Run the control string and write its output to `stream`; return the number
/// of consumed arguments. A stream that collects a logical block also takes the
/// layout operators.
fn format_to_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    control: &str,
    format_control: Word,
    arguments: &[Word],
    stream: Word,
) -> Result<usize, ObjectError> {
    let format_control = HeapRootedWord::new(ctx, format_control)?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let source = (control, format_control.get());
    let destination = Some(stream.get());
    let _independent = IndependentOutput::enter(destination);
    if !records_layout(&stream) {
        let line_start = ncl_lib_streams::character::known_output_line_start(
            ctx,
            runtime,
            ncl_lib_streams::Stream::from_word(stream.get()),
        )
        .map_err(|error| stream_write_error_to_object_error(ctx, stream.get(), error))?;
        let (output, consumed) = render(
            ctx,
            runtime,
            source,
            arguments,
            destination,
            |control, arguments, ctx, runtime| {
                let mut sink = StringSink::new();
                let mut output = FormatOutput::new(&mut sink, SizeLimit::of(runtime));
                output.line_start = match line_start {
                    ncl_lib_streams::character::OutputLineStart::Known(value) => value,
                    ncl_lib_streams::character::OutputLineStart::Untracked => true,
                    ncl_lib_streams::character::OutputLineStart::Disagree => false,
                };
                let consumed = run(control, arguments, ctx, runtime, &mut output)?;
                Ok((sink.into_string(), consumed))
            },
        )?;
        write_output(ctx, runtime, stream.get(), &output)?;
        return Ok(consumed);
    }
    let (output, consumed) = render(
        ctx,
        runtime,
        source,
        arguments,
        destination,
        execute_recorded,
    )?;
    write_layout(ctx, runtime, &stream, &output)
        .map_err(|error| stream_write_error_to_object_error(ctx, stream.get(), error))?;
    Ok(consumed)
}

fn execute_text(
    control: &FormatControl,
    arguments: &[Word],
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(String, usize), FormatError> {
    let mut sink = StringSink::new();
    let consumed = execute(control, arguments, ctx, runtime, &mut sink)?;
    Ok((sink.into_string(), consumed))
}

/// Parse the control string and execute it with `run`. `source` is its text and
/// the object that an error report names.
fn render<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: (&str, Word),
    arguments: &[Word],
    stream: Option<Word>,
    run: impl FnOnce(
        &FormatControl,
        &[Word],
        &mut ThreadContext,
        &Runtime,
    ) -> Result<(T, usize), FormatError>,
) -> Result<(T, usize), ObjectError> {
    let (control, format_control) = source;
    let words = [format_control, stream.unwrap_or(Word::NIL)];
    ncl_object::with_roots(ctx, &words, |ctx, roots| {
        let [format_control, rooted_stream] = roots else {
            return Err(ObjectError::Layout);
        };
        let error_stream = || stream.map(|_| **rooted_stream);
        let parsed = match parse(control) {
            Ok(parsed) => parsed,
            Err(error) => {
                let format_error = FormatError::new(
                    error.offset,
                    error.directive,
                    FormatErrorKind::Parse(error.kind),
                );
                return Err(format_error_to_object_error(
                    ctx,
                    runtime,
                    &format_error,
                    **format_control,
                    arguments,
                    error_stream(),
                ));
            }
        };
        run(&parsed, arguments, ctx, runtime).map_err(|error| {
            format_error_to_object_error(
                ctx,
                runtime,
                &error,
                **format_control,
                arguments,
                error_stream(),
            )
        })
    })
}

fn output_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    destination: Word,
) -> Result<Word, ObjectError> {
    if destination == Word::TRUE {
        standard_output(ctx, runtime)
    } else if matches!(classify_object(ctx, destination), ObjectRef::Stream(_)) {
        Ok(destination)
    } else {
        Err(ObjectError::TypeError)
    }
}

fn write_output(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    output: &str,
) -> Result<(), ObjectError> {
    let mut stream = stream;
    with_root(ctx, &mut stream, |ctx, stream| {
        let failure = {
            let mut writer = WriteCharSink::new(ctx, runtime, *stream)?;
            output
                .chars()
                .try_for_each(|character| writer.write_char(character))
                .err()
        };
        failure.map_or(Ok(()), |error| {
            Err(stream_write_error_to_object_error(ctx, *stream, error))
        })
    })
}

fn string_value(ctx: &ThreadContext, value: Word) -> Result<String, ObjectError> {
    if let ObjectRef::Character(character) = classify_object(ctx, value) {
        return char::from_u32(character)
            .map(|character| character.to_string())
            .ok_or(ObjectError::TypeError);
    }
    let value = if matches!(classify_object(ctx, value), ObjectRef::String(_)) {
        value
    } else if matches!(classify_object(ctx, value), ObjectRef::Symbol(_)) {
        symbol_name(ctx, value)?
    } else {
        return Err(ObjectError::TypeError);
    };
    (0..string_length(ctx, value)?)
        .map(|index| string_ref(ctx, value, index))
        .collect()
}

fn standard_output(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let mut package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    with_root(ctx, &mut package, |ctx, package| {
        let (mut symbol, _) =
            ncl_object::Package::from_word(*package).intern(ctx, runtime, "*STANDARD-OUTPUT*")?;
        with_root(ctx, &mut symbol, |ctx, symbol| symbol_value(ctx, *symbol))
    })
}

struct WriteCharSink<'a> {
    ctx: &'a mut ThreadContext,
    runtime: &'a Runtime,
    function: FunctionObject,
    stream: Word,
}

impl<'a> WriteCharSink<'a> {
    fn new(
        ctx: &'a mut ThreadContext,
        runtime: &'a Runtime,
        stream: Word,
    ) -> Result<Self, ObjectError> {
        let function = runtime
            .function(ctx, "COMMON-LISP", "WRITE-CHAR")
            .ok_or(ObjectError::UndefinedFunction)
            .and_then(FunctionObject::try_from)?;
        Ok(Self {
            ctx,
            runtime,
            function,
            stream,
        })
    }
}

impl WriteCharSink<'_> {
    fn write_char(&mut self, character: char) -> Result<(), ObjectError> {
        let character = Word::character(u32::from(character));
        ncl_object::with_root(self.ctx, &mut self.stream, |ctx, stream| {
            let args = [character, *stream];
            self.runtime
                .call_builtin(ctx, self.function, &args)
                .map(|_| ())
        })
    }
}

#[cfg(test)]
#[path = "registration/tests.rs"]
mod tests;
