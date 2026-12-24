use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, ThreadContext, Word, make_string, with_heap_rooted_slice,
};

use crate::builtin_arguments::{bounded_range, keyword_values};
use crate::builtin_support::{dynamic_read_options, pending_type_error, signal_reader_error};
use crate::call::call_common_lisp;
use crate::reader::{Datum, read_datum};
use crate::readtable::{SyntaxKind, syntax_kind};
use crate::string_argument::string_characters;
use crate::{CharSource, ReadError, StringSource};

const REQUIRED: &[Parameter] = &[Parameter {
    name: BuiltinName::new("STRING"),
    ty: ParameterType::Any,
}];
const OPTIONAL: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("EOF-ERROR-P"),
        ty: ParameterType::Any,
    },
    Parameter {
        name: BuiltinName::new("EOF-VALUE"),
        ty: ParameterType::Any,
    },
];
const REST: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};
const KEYS: &[Parameter] = &[
    Parameter {
        name: BuiltinName::new("START"),
        ty: ParameterType::Integer,
    },
    Parameter {
        name: BuiltinName::new("END"),
        ty: ParameterType::Integer,
    },
    Parameter {
        name: BuiltinName::new("PRESERVE-WHITESPACE"),
        ty: ParameterType::Any,
    },
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("READ-FROM-STRING"),
            ),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::new(REQUIRED, OPTIONAL, Some(REST), KEYS, false),
                    convention: BuiltinConvention::Adapted,
                },
                read_from_string_builtin,
                |args| Ok(args.as_slice().to_vec()),
            )
            .with_nested_evaluation(),
        )
        .map(|_| ())
}

#[derive(Clone, Copy)]
struct ReadArguments {
    eof_error_p: bool,
    eof_value_index: Option<usize>,
    start: usize,
    end: usize,
    preserve_whitespace: bool,
}

fn read_from_string_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        read_from_string_rooted(ctx, runtime, arguments, values)
    })
}

fn read_from_string_rooted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let input = arguments.first().ok_or(ObjectError::Layout)?.get();
    let Some(input) = string_characters(ctx, input)? else {
        pending_type_error(ctx, runtime, input, "STRING")?;
        return Err(ObjectError::TypeError);
    };
    let length = input.chars().count();
    let options = parse_arguments(ctx, runtime, arguments, length)?;
    let text = input
        .chars()
        .take(options.end)
        .skip(options.start)
        .collect::<String>();
    let mut source = StringSource::new(&text);
    let (read_options, readtable_root) = match dynamic_read_options(ctx, runtime) {
        Ok(options) => options,
        Err(error) => return signal_string_error(ctx, runtime, &text, &error),
    };
    let datum = match read_datum(ctx, runtime, &mut source, &read_options) {
        Ok(Some(datum)) => datum,
        Ok(None) if options.eof_error_p => {
            return signal_string_error(ctx, runtime, &text, &ReadError::UnexpectedEof);
        }
        Ok(None) => Datum::delimited(
            options
                .eof_value_index
                .and_then(|index| arguments.get(index))
                .map_or(Word::NIL, HeapRootedWord::get),
        ),
        Err(error) => return signal_string_error(ctx, runtime, &text, &error),
    };
    if !options.preserve_whitespace
        && datum.ends_in_token
        && let Ok(Some(ch)) = source.peek_char(ctx, runtime)
    {
        // dynamic_read_options rejected NIL; this root is not replaced while reading.
        let readtable = crate::Readtable::from_object(ncl_readtables::Readtable::from_word(
            readtable_root.get(),
        ));
        match syntax_kind(ctx, readtable, ch) {
            Ok(SyntaxKind::Whitespace) => {
                if let Err(error) = source.read_char(ctx, runtime) {
                    return signal_string_error(ctx, runtime, &text, &error);
                }
            }
            Ok(_) => {}
            Err(error) => return signal_string_error(ctx, runtime, &text, &error),
        }
    }
    let position = options
        .start
        .checked_add(source.position())
        .and_then(|value| i64::try_from(value).ok())
        .map(Word::fixnum)
        .ok_or(ObjectError::Layout)?;
    values.set(&[datum.word, position]);
    Ok(datum.word)
}

/// Signal `error` with a string stream over `text` as its stream, because
/// `READ-FROM-STRING` reads as if from one. A runtime without the streams
/// library has none to give.
fn signal_string_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    text: &str,
    error: &ReadError,
) -> Result<Word, ObjectError> {
    const MAKE_STREAM: &str = "MAKE-STRING-INPUT-STREAM";
    if matches!(error, ReadError::Object(_))
        || runtime.function(ctx, "COMMON-LISP", MAKE_STREAM).is_none()
    {
        return signal_reader_error(ctx, error, Word::NIL);
    }
    let string = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
    let stream = call_common_lisp(ctx, runtime, MAKE_STREAM, &[string])
        .or_else(|error| signal_reader_error(ctx, &error, Word::NIL))?;
    signal_reader_error(ctx, error, stream)
}

fn parse_arguments(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    string_length: usize,
) -> Result<ReadArguments, ObjectError> {
    let eof_error_p = arguments.get(1).map_or(Word::TRUE, HeapRootedWord::get) != Word::NIL;
    let eof_value_index = arguments.get(2).map(|_| 2);
    let [start, end, preserve_whitespace] = keyword_values(
        ctx,
        runtime,
        arguments.get(3..).unwrap_or_default(),
        ["START", "END", "PRESERVE-WHITESPACE"],
    )?;
    let (start, end) = bounded_range(ctx, runtime, start, end, string_length)?;
    Ok(ReadArguments {
        eof_error_p,
        eof_value_index,
        start,
        end,
        preserve_whitespace: preserve_whitespace.is_some_and(|value| value != Word::NIL),
    })
}
