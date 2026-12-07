use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, ObjectRef,
    Package, Parameter, ParameterType, ProgramError, Runtime, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object, make_cons, string_length, string_ref, symbol_name,
    symbol_package, symbol_value, with_heap_rooted_slice, with_root,
};

use crate::reader::read_with_token_kind;
use crate::readtable::{SyntaxKind, readtable_from_word, syntax_kind};
use crate::token::intern_common_lisp;
use crate::{
    CharSource, FloatFormat, ReadBase, ReadError, ReadEvaluation, ReadOptions, ReadSuppression,
    StringSource,
};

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
    runtime.register_builtin(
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
            identity_arguments,
        )
        .with_nested_evaluation(),
    )?;
    Ok(())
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
    let arguments = (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::Layout))
        .collect::<Result<Vec<_>, _>>()?;
    with_heap_rooted_slice(ctx, &arguments, |ctx, arguments| {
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
    if !matches!(classify_object(ctx, input), ObjectRef::String(_)) {
        pending_type_error(ctx, runtime, input, "STRING")?;
        return Err(ObjectError::TypeError);
    }
    let string_length = string_length(ctx, input)?;
    let options = parse_arguments(ctx, runtime, arguments, string_length)?;
    let text = (options.start..options.end)
        .map(|index| string_ref(ctx, input, index))
        .collect::<Result<String, _>>()?;
    let mut source = StringSource::new(&text);
    let (read_options, readtable_root) = match dynamic_read_options(ctx, runtime) {
        Ok(options) => options,
        Err(error) => return signal_reader_error(ctx, &error),
    };
    let (result, token) = match read_with_token_kind(ctx, runtime, &mut source, &read_options) {
        Ok((Some(value), token)) => (value, token),
        Ok((None, _)) if options.eof_error_p => return signal_end_of_file(ctx),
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
        && let Some(ch) = source.peek_char()
    {
        let readtable = match readtable_from_word(readtable_root.get()) {
            Ok(readtable) => readtable,
            Err(error) => return signal_reader_error(ctx, &error),
        };
        match syntax_kind(ctx, readtable, ch) {
            Ok(SyntaxKind::Whitespace) => {
                source.read_char();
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
    with_heap_rooted_slice(ctx, &[datum, Word::fixnum(length)], |ctx, arguments| {
        let datum = arguments.first().ok_or(ObjectError::Layout)?.get();
        let upper_bound = arguments.get(1).ok_or(ObjectError::Layout)?.get();
        let mut common_lisp = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        with_root(ctx, &mut common_lisp, |ctx, common_lisp| {
            let (mut integer, _) =
                Package::from_word(common_lisp.get()).intern(ctx, runtime, "INTEGER")?;
            with_root(ctx, &mut integer, |ctx, integer| {
                let mut upper = make_cons(ctx, runtime, upper_bound, Word::NIL)?;
                with_root(ctx, &mut upper, |ctx, upper| {
                    let mut lower = make_cons(ctx, runtime, Word::fixnum(0), upper.get())?;
                    with_root(ctx, &mut lower, |ctx, lower| {
                        let mut expected = make_cons(ctx, runtime, integer.get(), lower.get())?;
                        with_root(ctx, &mut expected, |ctx, expected| {
                            ctx.set_pending_lisp_error(LispError::Condition(
                                ConditionErrorData::TypeError {
                                    datum,
                                    expected_type: expected.get(),
                                },
                            ));
                            Ok(())
                        })
                    })
                })
            })
        })
    })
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

fn dynamic_read_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(ReadOptions, HeapRootedWord), ReadError> {
    let readtable = live_special_value(ctx, runtime, "*READTABLE*")?;
    let package = live_special_value(ctx, runtime, "*PACKAGE*")?;
    let float_word = live_special_value(ctx, runtime, "*READ-DEFAULT-FLOAT-FORMAT*")?;
    let current_package = package_name(ctx, package.get())?;
    let float_format = float_format(ctx, float_word.get())?;
    let read_base_word = live_special_value(ctx, runtime, "*READ-BASE*")?;
    let ObjectRef::Fixnum(read_base_value) = classify_object(ctx, read_base_word.get()) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let Ok(read_base_value) = u32::try_from(read_base_value) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let Ok(read_base) = ReadBase::new(read_base_value) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let mut options = ReadOptions::standard(ctx, runtime)?;
    let current_readtable = readtable_from_word(readtable.get())?;
    options.set_readtable(current_readtable);
    options.set_read_base(read_base.dynamic());
    options.set_read_evaluation(ReadEvaluation::Dynamic);
    options.set_read_suppression(ReadSuppression::Dynamic);
    options.set_default_float_format(float_format);
    options.set_current_package(current_package)?;
    Ok((options, readtable))
}

fn live_special_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<HeapRootedWord, ReadError> {
    let symbol = intern_common_lisp(ctx, runtime, name)?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    let value = symbol_value(ctx, symbol.get())?;
    HeapRootedWord::new(ctx, value).map_err(ReadError::from)
}

fn package_name(ctx: &ThreadContext, word: Word) -> Result<String, ReadError> {
    let ObjectRef::Package(package) = classify_object(ctx, word) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let name = Package::from_word(package).name(ctx)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map_err(ReadError::from)
}

fn float_format(ctx: &ThreadContext, word: Word) -> Result<FloatFormat, ReadError> {
    let ObjectRef::Symbol(_) = classify_object(ctx, word) else {
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let name = symbol_name(ctx, word)?;
    let name = (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()?;
    if matches!(name.as_str(), "SHORT-FLOAT" | "SINGLE-FLOAT") {
        Ok(FloatFormat::SingleFloat)
    } else if matches!(name.as_str(), "DOUBLE-FLOAT" | "LONG-FLOAT") {
        Ok(FloatFormat::DoubleFloat)
    } else {
        Err(ReadError::Object(ObjectError::TypeError))
    }
}

fn pending_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    expected_name: &str,
) -> Result<(), ObjectError> {
    let mut datum = datum;
    with_root(ctx, &mut datum, |ctx, datum| {
        let mut common_lisp = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        with_root(ctx, &mut common_lisp, |ctx, common_lisp| {
            let (mut expected, _) =
                Package::from_word(common_lisp.get()).intern(ctx, runtime, expected_name)?;
            with_root(ctx, &mut expected, |ctx, expected| {
                ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
                    datum: datum.get(),
                    expected_type: expected.get(),
                }));
                Ok(())
            })
        })
    })
}

const fn signal_end_of_file(ctx: &mut ThreadContext) -> Result<Word, ObjectError> {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::EndOfFile {
        stream: Word::NIL,
    }));
    Err(ObjectError::TypeError)
}

const fn signal_reader_error(
    ctx: &mut ThreadContext,
    error: &ReadError,
) -> Result<Word, ObjectError> {
    if let ReadError::Object(error) = error {
        return Err(*error);
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::ReaderError {
        stream: Word::NIL,
    }));
    Err(ObjectError::TypeError)
}

fn identity_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::Layout))
        .collect()
}
