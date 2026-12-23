use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, ObjectRef,
    Parameter, ParameterType, ProgramError, Runtime, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object, string_length, string_ref, symbol_name, symbol_package,
    with_heap_rooted_slice,
};

use crate::builtin_support::{
    dynamic_read_options, pending_integer_range_type_error, pending_type_error, signal_end_of_file,
    signal_reader_error,
};
use crate::reader::read_with_token_kind;
use crate::readtable::{SyntaxKind, syntax_kind};
use crate::string_argument::string_characters;
use crate::{CharSource, StringSource};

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
        Err(error) => return signal_reader_error(ctx, &error),
    };
    let (result, token) = match read_with_token_kind(ctx, runtime, &mut source, &read_options) {
        Ok((Some(value), token)) => (value, token),
        Ok((None, _)) if options.eof_error_p => return signal_end_of_file(ctx, Word::NIL),
        Ok((None, _)) => (
            options
                .eof_value_index
                .and_then(|index| arguments.get(index))
                .map_or(Word::NIL, HeapRootedWord::get),
            false,
        ),
        Err(error) => return signal_reader_error(ctx, &error),
    };
    if !options.preserve_whitespace
        && token
        && let Ok(Some(ch)) = source.peek_char(ctx, runtime)
    {
        // dynamic_read_options rejected NIL; this root is not replaced while reading.
        let readtable = crate::Readtable::from_object(ncl_readtables::Readtable::from_word(
            readtable_root.get(),
        ));
        match syntax_kind(ctx, readtable, ch) {
            Ok(SyntaxKind::Whitespace) => {
                if let Err(error) = source.read_char(ctx, runtime) {
                    return signal_reader_error(ctx, &error);
                }
            }
            Ok(_) => {}
            Err(error) => return signal_reader_error(ctx, &error),
        }
    }
    let position = options
        .start
        .checked_add(source.position())
        .and_then(|value| i64::try_from(value).ok())
        .map(Word::fixnum)
        .ok_or(ObjectError::Layout)?;
    values.set(&[result, position]);
    Ok(result)
}

fn parse_arguments(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    string_length: usize,
) -> Result<ReadArguments, ObjectError> {
    let eof_error_p = arguments.get(1).map_or(Word::TRUE, HeapRootedWord::get) != Word::NIL;
    let eof_value_index = arguments.get(2).map(|_| 2);
    let mut start = None;
    let mut end = None;
    let mut preserve_whitespace = None;
    let mut allow_other_keys = None;
    let mut unknown_keyword = false;
    let keyword_args = arguments.get(3..).unwrap_or_default();
    if !keyword_args.len().is_multiple_of(2) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
        return Err(ObjectError::TypeError);
    }
    // check-added-lines: allow(index) Array destructuring does not index a slice.
    for [key, value] in keyword_args.as_chunks::<2>().0 {
        let key = key.get();
        let value = value.get();
        match keyword_name(ctx, runtime, key)?.as_deref() {
            Some("START") if start.is_none() => start = Some(value),
            Some("END") if end.is_none() => end = Some(value),
            Some("PRESERVE-WHITESPACE") if preserve_whitespace.is_none() => {
                preserve_whitespace = Some(value != Word::NIL);
            }
            Some("ALLOW-OTHER-KEYS") if allow_other_keys.is_none() => {
                allow_other_keys = Some(value != Word::NIL);
            }
            Some("START" | "END" | "PRESERVE-WHITESPACE" | "ALLOW-OTHER-KEYS") => {}
            Some(_) | None => unknown_keyword = true,
        }
    }
    if unknown_keyword && allow_other_keys != Some(true) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    let start = match start {
        Some(value) => bounded_index(ctx, runtime, value, string_length)?,
        None => 0,
    };
    let end = match end {
        Some(value) if value != Word::NIL => bounded_index(ctx, runtime, value, string_length)?,
        Some(_) | None => string_length,
    };
    if start > end {
        pending_index_type_error(
            ctx,
            runtime,
            Word::fixnum(i64::try_from(start).map_err(|_| ObjectError::Layout)?),
            string_length,
        )?;
        return Err(ObjectError::TypeError);
    }
    Ok(ReadArguments {
        eof_error_p,
        eof_value_index,
        start,
        end,
        preserve_whitespace: preserve_whitespace.unwrap_or(false),
    })
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ObjectRef is non-exhaustive and all nonintegers are rejected"
)]
fn bounded_index(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
    length: usize,
) -> Result<usize, ObjectError> {
    let index = match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => usize::try_from(value).ok(),
        ObjectRef::Bignum(value) => {
            let bignum = ncl_object::Bignum::from_word(value);
            if bignum_sign(ctx, bignum)? {
                return invalid_index(ctx, runtime, word, length);
            }
            let mut result = 0_u128;
            for limb in bignum_limbs(ctx, bignum)?.iter().rev() {
                let Some(next) = result
                    .checked_mul(1_u128 << 32)
                    .and_then(|value| value.checked_add(u128::from(*limb)))
                else {
                    return invalid_index(ctx, runtime, word, length);
                };
                result = next;
            }
            usize::try_from(result).ok()
        }
        // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive; nonintegers are type errors.
        _ => {
            pending_type_error(ctx, runtime, word, "INTEGER")?;
            return Err(ObjectError::TypeError);
        }
    };
    match index {
        Some(index) if index <= length => Ok(index),
        Some(_) | None => invalid_index(ctx, runtime, word, length),
    }
}

fn invalid_index(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
    length: usize,
) -> Result<usize, ObjectError> {
    pending_index_type_error(ctx, runtime, word, length)?;
    Err(ObjectError::TypeError)
}

fn pending_index_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    length: usize,
) -> Result<(), ObjectError> {
    let length = i64::try_from(length).map_err(|_| ObjectError::Layout)?;
    pending_integer_range_type_error(ctx, runtime, datum, Word::fixnum(0), Word::fixnum(length))
        .or_else(|error| signal_reader_error(ctx, &error).map(|_| ()))
}

fn keyword_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    let keyword = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::PackageConflict)?;
    if symbol_package(ctx, word)? != keyword {
        return Ok(None);
    }
    let name = symbol_name(ctx, word)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}
