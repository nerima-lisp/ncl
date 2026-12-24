//! `READ`, `READ-PRESERVING-WHITESPACE`, and `READ-DELIMITED-LIST`.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, RustBuiltin, ThreadContext, Word, with_heap_rooted_slice,
};

use crate::builtin_support::{
    character_argument, dynamic_read_options, live_special_value, signal_end_of_file,
    signal_reader_error,
};
use crate::reader::{ReaderLabels, read_datum, read_list_until};
use crate::readtable::{SyntaxKind, readtable_from_word, syntax_kind};
use crate::{CharSource, LispStreamSource, ReadError};

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const READ_OPTIONAL: &[Parameter] = &[
    parameter("INPUT-STREAM"),
    parameter("EOF-ERROR-P"),
    parameter("EOF-VALUE"),
    parameter("RECURSIVE-P"),
];
const DELIMITED_REQUIRED: &[Parameter] = &[parameter("CHAR")];
const DELIMITED_OPTIONAL: &[Parameter] = &[parameter("INPUT-STREAM"), parameter("RECURSIVE-P")];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let read = LambdaList::with_optional(&[], READ_OPTIONAL);
    let delimited = LambdaList::with_optional(DELIMITED_REQUIRED, DELIMITED_OPTIONAL);
    let builtins: [(&str, LambdaList, RustBuiltin); 3] = [
        ("READ", read, read_builtin),
        ("READ-PRESERVING-WHITESPACE", read, read_preserving_builtin),
        (
            "READ-DELIMITED-LIST",
            delimited,
            read_delimited_list_builtin,
        ),
    ];
    for (name, lambda_list, function) in builtins {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list,
                    convention: BuiltinConvention::Adapted,
                },
                function,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )?;
    }
    Ok(())
}

fn read_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        read_object(ctx, runtime, arguments, false)
    })
}

fn read_preserving_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        read_object(ctx, runtime, arguments, true)
    })
}

/// The stream an input stream designator stands for.
fn input_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Option<&HeapRootedWord>,
) -> Result<LispStreamSource, ReadError> {
    let designator = designator.map_or(Word::NIL, HeapRootedWord::get);
    let stream = if designator == Word::NIL {
        live_special_value(ctx, runtime, "*STANDARD-INPUT*")?.get()
    } else if designator == Word::TRUE {
        live_special_value(ctx, runtime, "*TERMINAL-IO*")?.get()
    } else {
        designator
    };
    LispStreamSource::new(ctx, stream)
}

fn read_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    preserve_whitespace: bool,
) -> Result<Word, ObjectError> {
    let mut source = match input_stream(ctx, runtime, arguments.first()) {
        Ok(source) => source,
        Err(error) => return signal_reader_error(ctx, &error, Word::NIL),
    };
    let recursive = is_true(arguments.get(3));
    match read_from_source(ctx, runtime, &mut source, preserve_whitespace, recursive) {
        Ok(Some(value)) => Ok(value),
        Ok(None) if arguments.get(1).is_none_or(|word| word.get() != Word::NIL) => {
            signal_end_of_file(ctx, source.stream().unwrap_or(Word::NIL))
        }
        Ok(None) => Ok(arguments.get(2).map_or(Word::NIL, HeapRootedWord::get)),
        Err(error) => signal_reader_error(ctx, &error, source.stream().unwrap_or(Word::NIL)),
    }
}

fn is_true(argument: Option<&HeapRootedWord>) -> bool {
    argument.is_some_and(|word| word.get() != Word::NIL)
}

/// Read one form, consuming the whitespace that ended a token unless asked to
/// preserve it. A recursive read may be inside a backquote it cannot see.
fn read_from_source(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut LispStreamSource,
    preserve_whitespace: bool,
    recursive: bool,
) -> Result<Option<Word>, ReadError> {
    let (options, readtable) = dynamic_read_options(ctx, runtime)?;
    if recursive {
        options.set_open_backquotes(None);
    }
    let Some(datum) = read_datum(ctx, runtime, source, &options)? else {
        return Ok(None);
    };
    let form = HeapRootedWord::new(ctx, datum.word)?;
    if !preserve_whitespace
        && datum.ends_in_token
        && let Some(ch) = source.peek_char(ctx, runtime)?
        && syntax_kind(ctx, readtable_from_word(readtable.get())?, ch)? == SyntaxKind::Whitespace
    {
        source.read_char(ctx, runtime)?;
    }
    Ok(Some(form.get()))
}

fn read_delimited_list_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        let closer = character_argument(ctx, runtime, arguments.first())?;
        let mut source = match input_stream(ctx, runtime, arguments.get(1)) {
            Ok(source) => source,
            Err(error) => return signal_reader_error(ctx, &error, Word::NIL),
        };
        dynamic_read_options(ctx, runtime)
            .and_then(|(options, readtable)| {
                if is_true(arguments.get(2)) {
                    options.set_open_backquotes(None);
                }
                let mut labels = ReaderLabels::new();
                read_list_until(
                    ctx,
                    runtime,
                    &mut source,
                    &options,
                    &readtable,
                    &mut labels,
                    closer,
                )
            })
            .or_else(|error| signal_reader_error(ctx, &error, source.stream().unwrap_or(Word::NIL)))
    })
}
