use std::collections::HashSet;

use ncl_object::{
    Bignum, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, LambdaList, LispError, ObjectError, ObjectRef,
    Parameter, ParameterType, ProgramError, Runtime, RustBuiltin, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, symbol_name, symbol_package,
};

use crate::builtins::{call_builtin, emit, output_stream, with_specials};
use crate::circle::scope::IndependentOutput;
use crate::dispatch::current_dispatch;
use crate::opaque::builtin_error;
use crate::{PrintOptions, write_to_string};

const OBJECT: Parameter = Parameter {
    name: BuiltinName::new("OBJECT"),
    ty: ParameterType::Any,
};
const OPTIONS: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<(), ObjectError> {
    let (builtin_name, lambda_list, function): (&'static str, LambdaList, RustBuiltin) =
        if name == "PRINC-TO-STRING" {
            (
                "PRINC-TO-STRING",
                LambdaList::fixed(&[OBJECT]),
                princ_to_string,
            )
        } else if name == "PRIN1-TO-STRING" {
            (
                "PRIN1-TO-STRING",
                LambdaList::fixed(&[OBJECT]),
                prin1_to_string,
            )
        } else if name == "WRITE-TO-STRING" {
            (
                "WRITE-TO-STRING",
                LambdaList::with_rest(&[OBJECT], OPTIONS),
                write_to_string_builtin,
            )
        } else {
            return Err(ObjectError::Layout); // check-added-lines: allow(wildcard) reject names outside this registration surface
        };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(builtin_name)),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list,
                convention: BuiltinConvention::Adapted,
            },
            function,
            identity_arguments,
        ),
    )?;
    Ok(())
}

fn princ_to_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    to_string_builtin(ctx, runtime, args, false, Some(false))
}

fn prin1_to_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    to_string_builtin(ctx, runtime, args, true, None)
}

fn write_to_string_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let options = write_options(ctx, runtime, args, false)?;
    let bindings = bindings(ctx, runtime, args)?;
    with_specials(ctx, runtime, &bindings, |ctx| {
        render(ctx, runtime, &object, options)
    })
}

/// The string `object` prints as. An entry of the pretty dispatch table writes
/// to a string stream; everything else is printer text.
fn render(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: &HeapRootedWord,
    options: PrintOptions,
) -> Result<Word, ObjectError> {
    let _independent = IndependentOutput::enter(None);
    if !options.pretty() || current_dispatch(ctx, runtime, object.get())? == Word::NIL {
        return write_to_string(ctx, runtime, object.get(), &options)
            .map_err(|error| builtin_error(ctx, runtime, &error));
    }
    let stream = call_builtin(ctx, runtime, "MAKE-STRING-OUTPUT-STREAM", &[])?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    emit(ctx, runtime, object.get(), stream.get(), options)?;
    call_builtin(ctx, runtime, "GET-OUTPUT-STREAM-STRING", &[stream.get()])
}

/// `WRITE`, which `ncl-lib-streams` registers over this builtin.
pub fn write_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    write_options(ctx, runtime, args, true)?;
    let stream = output_stream(ctx, runtime, keyword_value(ctx, runtime, args, "STREAM")?)?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let bindings = bindings(ctx, runtime, args)?;
    with_specials(ctx, runtime, &bindings, |ctx| {
        let options = PrintOptions::from_specials(ctx, runtime);
        emit(ctx, runtime, object.get(), stream.get(), options)
    })?;
    Ok(object.get())
}

/// The keyword arguments that name a printer variable.
const VARIABLE_KEYS: [(&str, &str); 15] = [
    ("ARRAY", "*PRINT-ARRAY*"),
    ("BASE", "*PRINT-BASE*"),
    ("CASE", "*PRINT-CASE*"),
    ("CIRCLE", "*PRINT-CIRCLE*"),
    ("ESCAPE", "*PRINT-ESCAPE*"),
    ("GENSYM", "*PRINT-GENSYM*"),
    ("LENGTH", "*PRINT-LENGTH*"),
    ("LEVEL", "*PRINT-LEVEL*"),
    ("LINES", "*PRINT-LINES*"),
    ("MISER-WIDTH", "*PRINT-MISER-WIDTH*"),
    ("PPRINT-DISPATCH", "*PRINT-PPRINT-DISPATCH*"),
    ("PRETTY", "*PRINT-PRETTY*"),
    ("RADIX", "*PRINT-RADIX*"),
    ("READABLY", "*PRINT-READABLY*"),
    ("RIGHT-MARGIN", "*PRINT-RIGHT-MARGIN*"),
];

/// The value of the first `name` keyword argument.
fn keyword_value(
    ctx: &ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    name: &str,
) -> Result<Option<Word>, ObjectError> {
    for index in (1..args.len()).step_by(2) {
        let key = args.get(index).ok_or(ObjectError::TypeError)?;
        if key_name(ctx, runtime, key)?.as_deref() == Some(name) {
            return args.get(index + 1).map(Some).ok_or(ObjectError::TypeError);
        }
    }
    Ok(None)
}

/// The variable bindings the keyword arguments ask for.
fn bindings(
    ctx: &ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<Vec<(&'static str, Word)>, ObjectError> {
    let mut bindings = Vec::new();
    for (key, variable) in VARIABLE_KEYS {
        if let Some(value) = keyword_value(ctx, runtime, args, key)? {
            bindings.push((variable, value));
        }
    }
    Ok(bindings)
}

fn to_string_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    escape: bool,
    readably: Option<bool>,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let mut options = PrintOptions::from_specials(ctx, runtime).with_escape(escape);
    if let Some(readably) = readably {
        options = options.with_readably(readably);
    }
    render(ctx, runtime, &object, options)
}

/// Record a malformed keyword argument list.
const fn program_error(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}

fn write_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    accepts_stream: bool,
) -> Result<PrintOptions, ObjectError> {
    let Some(option_count) = args.len().checked_sub(1) else {
        return Err(ObjectError::TypeError);
    };
    if option_count % 2 != 0 {
        return Err(program_error(ctx, ProgramError::OddKeywordArguments));
    }
    let mut options = PrintOptions::from_specials(ctx, runtime);
    let allow_other_keys = allow_other_keys(ctx, runtime, args)?;
    let mut supplied = HashSet::new();
    for index in (1..args.len()).step_by(2) {
        let key = args.get(index).ok_or(ObjectError::TypeError)?;
        let value = args.get(index + 1).ok_or(ObjectError::TypeError)?;
        let Some(name) = key_name(ctx, runtime, key)? else {
            if allow_other_keys {
                continue;
            }
            return Err(program_error(ctx, ProgramError::UnknownKeyword));
        };
        if name == "ALLOW-OTHER-KEYS" {
            continue;
        }
        if !supplied.insert(name.clone()) {
            continue;
        }
        options = if name == "ARRAY" {
            options.with_array(value != Word::NIL)
        } else if name == "BASE" {
            let ObjectRef::Fixnum(base) = classify_object(ctx, value) else {
                return Err(ObjectError::TypeError);
            };
            let base = u32::try_from(base).map_err(|_| ObjectError::TypeError)?;
            options.try_with_base(base).ok_or(ObjectError::TypeError)?
        } else if name == "CASE" {
            let name = keyword_name(ctx, runtime, value)?;
            let case = if name == "UPCASE" {
                crate::PrintCase::Upcase
            } else if name == "DOWNCASE" {
                crate::PrintCase::Downcase
            } else if name == "CAPITALIZE" {
                crate::PrintCase::Capitalize
            } else {
                return Err(ObjectError::TypeError); // check-added-lines: allow(wildcard) reject unknown CASE values
            };
            options.with_case(case)
        } else if name == "CIRCLE" {
            options.with_circle(value != Word::NIL)
        } else if name == "ESCAPE" {
            options.with_escape(value != Word::NIL)
        } else if name == "GENSYM" {
            options.with_gensym(value != Word::NIL)
        } else if name == "LENGTH" {
            options.with_length(nonnegative_option(ctx, value)?)
        } else if name == "LEVEL" {
            options.with_level(nonnegative_option(ctx, value)?)
        } else if name == "PRETTY" {
            options.with_pretty(value != Word::NIL)
        } else if name == "RADIX" {
            options.with_radix(value != Word::NIL)
        } else if name == "READABLY" {
            options.with_readably(value != Word::NIL)
        } else if allow_other_keys
            || (accepts_stream && name == "STREAM")
            || matches!(
                name.as_str(),
                "LINES" | "MISER-WIDTH" | "PPRINT-DISPATCH" | "RIGHT-MARGIN"
            )
        {
            options
        } else {
            return Err(program_error(ctx, ProgramError::UnknownKeyword));
        };
    }
    Ok(options)
}

fn allow_other_keys(
    ctx: &ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<bool, ObjectError> {
    for index in (1..args.len()).step_by(2) {
        let key = args.get(index).ok_or(ObjectError::TypeError)?;
        let value = args.get(index + 1).ok_or(ObjectError::TypeError)?;
        if key_name(ctx, runtime, key)?.as_deref() == Some("ALLOW-OTHER-KEYS") {
            return Ok(value != Word::NIL);
        }
    }
    Ok(false)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "ObjectRef is non-exhaustive; other object kinds cannot be limits"
)]
fn nonnegative_option(ctx: &ThreadContext, value: Word) -> Result<Option<usize>, ObjectError> {
    if value == Word::NIL {
        return Ok(None);
    }
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) => usize::try_from(value)
            .map(Some)
            .map_err(|_| ObjectError::TypeError),
        ObjectRef::Bignum(value) => {
            let value = Bignum::from_word(value);
            if bignum_sign(ctx, value)? {
                return Err(ObjectError::TypeError);
            }
            let mut magnitude = 0_u128;
            for limb in bignum_limbs(ctx, value)?.into_iter().rev() {
                let Some(next) = magnitude
                    .checked_mul(1_u128 << u32::BITS)
                    .and_then(|value| value.checked_add(u128::from(limb)))
                else {
                    return Ok(Some(usize::MAX));
                };
                magnitude = next;
            }
            Ok(Some(usize::try_from(magnitude).unwrap_or(usize::MAX)))
        }
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) only nonnegative integers are valid limits
    }
}

fn keyword_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    symbol: Word,
) -> Result<String, ObjectError> {
    option_name(ctx, runtime, symbol)?.ok_or(ObjectError::TypeError)
}

/// The keyword name of an argument key. A key that is not a symbol names no
/// keyword, so that `:ALLOW-OTHER-KEYS` can admit it (CLHS 3.4.1.4.1).
fn key_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    key: Word,
) -> Result<Option<String>, ObjectError> {
    if !matches!(classify_object(ctx, key), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    option_name(ctx, runtime, key)
}

pub fn option_name(
    ctx: &ThreadContext,
    runtime: &Runtime,
    symbol: Word,
) -> Result<Option<String>, ObjectError> {
    if !matches!(classify_object(ctx, symbol), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    let keyword = runtime
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    if symbol_package(ctx, symbol)? != keyword {
        return Ok(None);
    }
    let name = symbol_name(ctx, symbol)?;
    let length = ncl_object::string_length(ctx, name)?;
    let mut text = String::with_capacity(length);
    for index in 0..length {
        text.push(ncl_object::string_ref(ctx, name, index)?);
    }
    Ok(Some(text))
}

fn identity_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect()
}
