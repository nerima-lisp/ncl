use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, LambdaList, LispError, MultipleValues, ObjectError, Parameter,
    ParameterType, Runtime, ThreadContext, Word, with_heap_rooted_slice,
};

use crate::builtin_arguments::{bounded_range, keyword_values};
use crate::builtin_support::{
    pending_integer_range_type_error, pending_type_error, signal_reader_error,
};
use crate::string_argument::string_characters;
use crate::{ReadError, parse_integer};

const REQUIRED: &[Parameter] = &[Parameter {
    name: BuiltinName::new("STRING"),
    ty: ParameterType::Any,
}];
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
        name: BuiltinName::new("RADIX"),
        ty: ParameterType::Integer,
    },
    Parameter {
        name: BuiltinName::new("JUNK-ALLOWED"),
        ty: ParameterType::Any,
    },
];

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("PARSE-INTEGER"),
            ),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::new(REQUIRED, &[], Some(REST), KEYS, false),
                    convention: BuiltinConvention::Adapted,
                },
                parse_integer_builtin,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )
        .map(|_| ())
}

fn parse_integer_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    with_heap_rooted_slice(ctx, args.as_slice(), |ctx, arguments| {
        parse_integer_rooted(ctx, runtime, arguments, values)
    })
}

fn parse_integer_rooted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[HeapRootedWord],
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let input = arguments.first().ok_or(ObjectError::Layout)?.get();
    let Some(string) = string_characters(ctx, input)? else {
        pending_type_error(ctx, runtime, input, "STRING")?;
        return Err(ObjectError::TypeError);
    };
    let [start, end, radix, junk_allowed] = keyword_values(
        ctx,
        runtime,
        arguments.get(1..).unwrap_or_default(),
        ["START", "END", "RADIX", "JUNK-ALLOWED"],
    )?;
    let radix = match radix {
        Some(word) => radix_value(ctx, runtime, word)?,
        None => 10,
    };
    let junk_allowed = junk_allowed.is_some_and(|value| value != Word::NIL);
    let (start, end) = bounded_range(ctx, runtime, start, end, string.chars().count())?;
    let (integer, index) = match parse_integer(
        ctx,
        runtime,
        &string,
        Some(radix),
        Some(start),
        Some(end),
        junk_allowed,
    ) {
        Ok(parsed) => parsed,
        Err(ReadError::InvalidNumber(_)) => {
            ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::ParseError));
            return Err(ObjectError::TypeError);
        }
        Err(error) => return signal_reader_error(ctx, &error, Word::NIL),
    };
    let integer = integer.unwrap_or(Word::NIL);
    let index = i64::try_from(index).map_err(|_| ObjectError::Layout)?;
    values.set(&[integer, Word::fixnum(index)]);
    Ok(integer)
}

fn radix_value(ctx: &mut ThreadContext, runtime: &Runtime, word: Word) -> Result<u32, ObjectError> {
    if let Some(radix) = word
        .as_fixnum()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|radix| (2..=36).contains(radix))
    {
        return Ok(radix);
    }
    pending_integer_range_type_error(ctx, runtime, word, Word::fixnum(2), Word::fixnum(36))
        .or_else(|error| signal_reader_error(ctx, &error, Word::NIL).map(|_| ()))?;
    Err(ObjectError::TypeError)
}
