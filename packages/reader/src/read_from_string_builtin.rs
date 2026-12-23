use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, ObjectRef,
    Package, Parameter, ParameterType, ProgramError, Runtime, ThreadContext, Word, bignum_limbs,
    bignum_sign, classify_object, make_cons, string_length, string_ref, symbol_name,
    symbol_package, symbol_value, with_heap_rooted_slice,
};

use crate::reader::read_with_token_kind;
use crate::readtable::{SyntaxKind, readtablep, syntax_kind};
use crate::string_argument::string_characters;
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
        // dynamic_read_options rejected NIL; this root is not replaced while reading.
        let readtable = crate::Readtable::from_object(ncl_readtables::Readtable::from_word(
            readtable_root.get(),
        ));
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

/// The values of `names` in a keyword argument tail; the leftmost occurrence
/// wins (CLHS 3.4.1.4). The words are not rooted: consume them before the next
/// allocation.
pub fn keyword_values<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    names: [&str; N],
) -> Result<[Option<Word>; N], ObjectError> {
    if !arguments.len().is_multiple_of(2) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
        return Err(ObjectError::TypeError);
    }
    let mut found = [None; N];
    let mut allow_other_keys = None;
    let mut unknown_keyword = false;
    // check-added-lines: allow(index) Array destructuring does not index a slice.
    for [key, value] in arguments.as_chunks::<2>().0 {
        let value = value.get();
        let name = keyword_name(ctx, runtime, key.get())?;
        if name.as_deref() == Some("ALLOW-OTHER-KEYS") {
            allow_other_keys.get_or_insert(value != Word::NIL);
            continue;
        }
        let slot = name
            .and_then(|name| names.iter().position(|candidate| *candidate == name))
            .and_then(|position| found.get_mut(position));
        match slot {
            Some(slot) => {
                slot.get_or_insert(value);
            }
            None => unknown_keyword = true,
        }
    }
    if unknown_keyword && allow_other_keys != Some(true) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    Ok(found)
}

/// The `:START` and `:END` bounding indices of a string of `length` characters.
pub fn bounded_range(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    start: Option<Word>,
    end: Option<Word>,
    length: usize,
) -> Result<(usize, usize), ObjectError> {
    let start = match start {
        Some(value) => bounded_index(ctx, runtime, value, length)?,
        None => 0,
    };
    let end = match end {
        Some(value) if value != Word::NIL => bounded_index(ctx, runtime, value, length)?,
        Some(_) | None => length,
    };
    if start > end {
        pending_index_type_error(
            ctx,
            runtime,
            Word::fixnum(i64::try_from(start).map_err(|_| ObjectError::Layout)?),
            length,
        )?;
        return Err(ObjectError::TypeError);
    }
    Ok((start, end))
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

fn dynamic_read_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(ReadOptions, HeapRootedWord), ReadError> {
    let readtable = live_special_value(ctx, runtime, "*READTABLE*")?;
    let package = live_special_value(ctx, runtime, "*PACKAGE*")?;
    let float_word = live_special_value(ctx, runtime, "*READ-DEFAULT-FLOAT-FORMAT*")?;
    let ObjectRef::Package(package_word) = classify_object(ctx, package.get()) else {
        pending_type_error(ctx, runtime, package.get(), "PACKAGE")?;
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let current_package = package_name(ctx, Package::from_word(package_word))?;
    let float_format = match float_format(ctx, float_word.get()) {
        Ok(format) => format,
        Err(ReadError::Object(ObjectError::TypeError)) => {
            pending_float_type_error(ctx, runtime, float_word.get())?;
            return Err(ReadError::Object(ObjectError::TypeError));
        }
        Err(error) => return Err(error),
    };
    let read_base_word = live_special_value(ctx, runtime, "*READ-BASE*")?;
    let read_base = if let ObjectRef::Fixnum(value) = classify_object(ctx, read_base_word.get()) {
        u32::try_from(value)
            .ok()
            .and_then(|value| ReadBase::new(value).ok())
    } else {
        None
    };
    let Some(read_base) = read_base else {
        pending_integer_range_type_error(
            ctx,
            runtime,
            read_base_word.get(),
            Word::fixnum(2),
            Word::fixnum(36),
        )?;
        return Err(ReadError::Object(ObjectError::TypeError));
    };
    let mut options = ReadOptions::standard(ctx, runtime)?;
    if !readtablep(ctx, readtable.get()) {
        pending_type_error(ctx, runtime, readtable.get(), "READTABLE")?;
        return Err(ReadError::Object(ObjectError::TypeError));
    }
    let current_readtable =
        crate::Readtable::from_object(ncl_readtables::Readtable::from_word(readtable.get()));
    options.set_readtable(current_readtable);
    options.set_read_base(read_base.dynamic());
    options.set_read_evaluation(ReadEvaluation::Dynamic);
    options.set_read_suppression(ReadSuppression::Dynamic);
    options.set_default_float_format(float_format);
    options.set_current_package(current_package)?;
    Ok((options, readtable))
}

pub fn pending_integer_range_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    lower: Word,
    upper: Word,
) -> Result<(), ReadError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let symbol = intern_common_lisp(ctx, runtime, "INTEGER")?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    let tail = make_cons(ctx, runtime, upper, Word::NIL)?;
    let tail = HeapRootedWord::new(ctx, tail)?;
    let next = make_cons(ctx, runtime, lower, tail.get())?;
    tail.set(next);
    let expected = make_cons(ctx, runtime, symbol.get(), tail.get())?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type: expected,
    }));
    Ok(())
}

fn pending_float_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
) -> Result<(), ReadError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    for name in [
        "LONG-FLOAT",
        "DOUBLE-FLOAT",
        "SINGLE-FLOAT",
        "SHORT-FLOAT",
        "MEMBER",
    ] {
        let symbol = intern_common_lisp(ctx, runtime, name)?;
        list.set(make_cons(ctx, runtime, symbol, list.get())?);
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type: list.get(),
    }));
    Ok(())
}

pub fn live_special_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<HeapRootedWord, ReadError> {
    let symbol = intern_common_lisp(ctx, runtime, name)?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    let value = symbol_value(ctx, symbol.get())?;
    HeapRootedWord::new(ctx, value).map_err(ReadError::from)
}

fn package_name(ctx: &ThreadContext, package: Package) -> Result<String, ReadError> {
    let name = package.name(ctx)?;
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

pub fn pending_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    expected_name: &str,
) -> Result<(), ObjectError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let expected = intern_common_lisp(ctx, runtime, expected_name)
        .or_else(|error| signal_reader_error(ctx, &error))?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type: expected,
    }));
    Ok(())
}

const fn signal_end_of_file(ctx: &mut ThreadContext) -> Result<Word, ObjectError> {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::EndOfFile {
        stream: Word::NIL,
    }));
    Err(ObjectError::TypeError)
}

pub const fn signal_reader_error(
    ctx: &mut ThreadContext,
    error: &ReadError,
) -> Result<Word, ObjectError> {
    if matches!(error, ReadError::UnexpectedEof) {
        return signal_end_of_file(ctx);
    }
    if let ReadError::Object(error) = error {
        return Err(*error);
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::ReaderError {
        stream: Word::NIL,
    }));
    Err(ObjectError::TypeError)
}
