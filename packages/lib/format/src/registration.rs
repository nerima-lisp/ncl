use ncl_object::typed::{
    ConditionErrorData, FormatErrorCause, FormatErrorData, FormatParseError, FormatPrintError,
    LispError, StreamError,
};
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, LambdaList, MultipleValues, ObjectError, ObjectRef, Parameter,
    ParameterType, Runtime, ThreadContext, Word, car, cdr, classify_object, make_cons, make_string,
    string_length, string_ref, symbol_name, symbol_value, with_root,
};
use ncl_printer::{PrintError, StringSink};

use crate::control::{apply_to_stream, apply_to_string};
use crate::{FormatError, FormatErrorKind, ParseErrorKind, execute, parse};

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
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    runtime.register_builtin(
        &mut ctx,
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
        &mut ctx,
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
                    let (output, _) =
                        render(ctx, runtime, &control, *format_control, arguments, None)?;
                    return make_string(ctx, runtime, &output.chars().collect::<Vec<_>>());
                }
                let mut stream = output_stream(ctx, runtime, *destination)?;
                with_root(ctx, &mut stream, |ctx, stream| {
                    let (output, _) = render(
                        ctx,
                        runtime,
                        &control,
                        *format_control,
                        arguments,
                        Some(*stream),
                    )?;
                    write_output(ctx, runtime, *stream, &output)?;
                    Ok(Word::NIL)
                })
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
        let (output, _) = apply_to_string(ctx, runtime, function, arguments)?;
        return make_string(ctx, runtime, &output.chars().collect::<Vec<_>>());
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
                let mut target = output_stream(ctx, runtime, *stream)?;
                let consumed = with_root(ctx, &mut target, |ctx, target| {
                    ncl_object::with_rooted_slice(ctx, &arguments, |ctx, arguments| {
                        let (output, consumed) = render(
                            ctx,
                            runtime,
                            &control,
                            *format_control,
                            arguments,
                            Some(*target),
                        )?;
                        write_output(ctx, runtime, *target, &output)?;
                        Ok::<_, ObjectError>(consumed)
                    })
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

fn render(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    control: &str,
    format_control: Word,
    arguments: &[Word],
    stream: Option<Word>,
) -> Result<(String, usize), ObjectError> {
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
        let mut sink = StringSink::new();
        let consumed = execute(&parsed, arguments, ctx, runtime, &mut sink).map_err(|error| {
            format_error_to_object_error(
                ctx,
                runtime,
                &error,
                **format_control,
                arguments,
                error_stream(),
            )
        })?;
        Ok((sink.into_string(), consumed))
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

fn format_error_to_object_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: &FormatError,
    format_control: Word,
    arguments: &[Word],
    stream: Option<Word>,
) -> ObjectError {
    if let Some(mut stream) = stream {
        return match with_root(ctx, &mut stream, |ctx, stream| {
            Ok(record_format_error(
                ctx,
                runtime,
                error,
                format_control,
                arguments,
                Some(*stream),
            ))
        }) {
            Ok(error) | Err(error) => error,
        };
    }
    record_format_error(ctx, runtime, error, format_control, arguments, None)
}

const fn stream_write_error_to_object_error(
    ctx: &mut ThreadContext,
    stream: Word,
    error: ObjectError,
) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::StreamError {
        kind: StreamError::Io,
        stream,
    }));
    error
}

fn record_format_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    error: &FormatError,
    format_control: Word,
    arguments: &[Word],
    stream: Option<Word>,
) -> ObjectError {
    if let FormatErrorKind::NotAList(datum) = error.kind {
        return match list_type_error(ctx, runtime, datum) {
            Ok(error) | Err(error) => error,
        };
    }
    let format_arguments = match format_argument_list(ctx, runtime, arguments) {
        Ok(arguments) => arguments,
        Err(error) => return error,
    };
    ctx.set_pending_lisp_error(LispError::FormatError(FormatErrorData {
        cause: format_error_cause(&error.kind),
        position: error.position,
        directive: error.directive,
        format_control,
        format_arguments,
        stream,
    }));
    match &error.kind {
        FormatErrorKind::Print(PrintError::Object(error)) => *error,
        FormatErrorKind::Parse(_)
        | FormatErrorKind::MissingArgument
        | FormatErrorKind::WrongArgumentType
        | FormatErrorKind::InvalidParameter
        | FormatErrorKind::InvalidDirectiveUse
        | FormatErrorKind::ImproperList
        | FormatErrorKind::NotAList(_)
        | FormatErrorKind::Print(
            PrintError::Sink(_) | PrintError::NotReadable(_) | PrintError::Circularity,
        ) => ObjectError::TypeError,
    }
}

/// Record that `datum` is not of the type `LIST`.
fn list_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
) -> Result<ObjectError, ObjectError> {
    let datum = ncl_object::HeapRootedWord::new(ctx, datum)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (expected_type, _) =
        ncl_object::Package::from_word(package).intern(ctx, runtime, "LIST")?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Ok(ObjectError::TypeError)
}

fn format_argument_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    ncl_object::with_rooted_slice(ctx, arguments, |ctx, arguments| {
        let list = ncl_object::HeapRootedWord::new(ctx, Word::NIL)?;
        for argument in arguments.iter().rev() {
            list.set(make_cons(ctx, runtime, *argument, list.get())?);
        }
        Ok(list.get())
    })
}

const fn format_error_cause(error: &FormatErrorKind) -> FormatErrorCause {
    match error {
        FormatErrorKind::Parse(kind) => FormatErrorCause::Parse(match kind {
            ParseErrorKind::UnterminatedDirective => FormatParseError::UnterminatedDirective,
            ParseErrorKind::InvalidParameter => FormatParseError::InvalidParameter,
            ParseErrorKind::MissingDirective => FormatParseError::MissingDirective,
            ParseErrorKind::UnknownDirective => FormatParseError::UnknownDirective,
            ParseErrorKind::UnexpectedTerminator => FormatParseError::UnexpectedTerminator,
            ParseErrorKind::UnterminatedConstruct { expected } => {
                FormatParseError::UnterminatedConstruct {
                    expected: *expected,
                }
            }
            ParseErrorKind::UnterminatedFunctionName => FormatParseError::UnterminatedFunctionName,
        }),
        FormatErrorKind::MissingArgument => FormatErrorCause::MissingArgument,
        FormatErrorKind::WrongArgumentType => FormatErrorCause::WrongArgumentType,
        FormatErrorKind::InvalidParameter => FormatErrorCause::InvalidParameter,
        FormatErrorKind::InvalidDirectiveUse => FormatErrorCause::InvalidDirectiveUse,
        FormatErrorKind::ImproperList | FormatErrorKind::NotAList(_) => {
            FormatErrorCause::ImproperList
        }
        FormatErrorKind::Print(PrintError::Object(error)) => {
            FormatErrorCause::Print(FormatPrintError::Object(*error))
        }
        FormatErrorKind::Print(PrintError::Sink(_)) => {
            FormatErrorCause::Print(FormatPrintError::Sink)
        }
        FormatErrorKind::Print(PrintError::NotReadable(_)) => {
            FormatErrorCause::Print(FormatPrintError::NotReadable)
        }
        FormatErrorKind::Print(PrintError::Circularity) => {
            FormatErrorCause::Print(FormatPrintError::Circularity)
        }
    }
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
