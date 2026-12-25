//! Helpers shared by the reader builtins: live reader variables and errors.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    FunctionObject, HeapRootedWord, LispError, ObjectError, ObjectRef, Package, Runtime,
    ThreadContext, Word, classify_object, make_cons, string_length, string_ref, symbol_name,
    symbol_value,
};

use crate::reader::read_rooted;
use crate::readtable::{SyntaxKind, readtablep, syntax_kind};
use crate::token::{intern_common_lisp, intern_in};
use crate::{
    CharSource, FloatFormat, ReadBase, ReadError, ReadEvaluation, ReadOptions, ReadSuppression,
    Readtable,
};

pub fn dynamic_read_options(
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

/// Read one form, consuming the whitespace that ended a token unless asked to
/// preserve it. A recursive read may be inside a backquote it cannot see.
pub fn read_from_source(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    preserve_whitespace: bool,
    recursive: bool,
) -> Result<Option<Word>, ReadError> {
    let (options, readtable) = dynamic_read_options(ctx, runtime)?;
    if recursive {
        options.set_open_backquotes(None);
    }
    let Some((form, ends_in_token)) = read_rooted(ctx, runtime, source, &options)? else {
        return Ok(None);
    };
    if !preserve_whitespace
        && ends_in_token
        && let Some(ch) = source.peek_char(ctx, runtime)?
        && syntax_kind(ctx, Readtable::from_word(readtable.get()), ch)? == SyntaxKind::Whitespace
    {
        source.read_char(ctx, runtime)?;
    }
    Ok(Some(form.get()))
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

pub fn pending_float_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
) -> Result<(), ReadError> {
    let members = ["SHORT-FLOAT", "SINGLE-FLOAT", "DOUBLE-FLOAT", "LONG-FLOAT"];
    pending_member_type_error(ctx, runtime, datum, "COMMON-LISP", &members)
}

/// Leave a `TYPE-ERROR` whose expected type is `(MEMBER ...)` over the symbols
/// `members` of `package`.
pub fn pending_member_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    package: &str,
    members: &[&str],
) -> Result<(), ReadError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    let operator = [("COMMON-LISP", "MEMBER")];
    let members = members.iter().rev().map(|name| (package, *name));
    for (package, name) in members.chain(operator) {
        let symbol = intern_in(ctx, runtime, package, name)?;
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

pub fn package_name(ctx: &ThreadContext, package: Package) -> Result<String, ReadError> {
    let name = package.name(ctx)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map_err(ReadError::from)
}

pub fn float_format(ctx: &ThreadContext, word: Word) -> Result<FloatFormat, ReadError> {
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
        .or_else(|error| signal_reader_error(ctx, &error, Word::NIL))?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type: expected,
    }));
    Ok(())
}

pub const fn signal_end_of_file(
    ctx: &mut ThreadContext,
    stream: Word,
) -> Result<Word, ObjectError> {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::EndOfFile {
        stream,
    }));
    Err(ObjectError::TypeError)
}

/// Leave the condition `error` stands for, whose `STREAM-ERROR-STREAM` is
/// `stream`, or `NIL` when the failure did not come from reading a stream.
pub const fn signal_reader_error(
    ctx: &mut ThreadContext,
    error: &ReadError,
    stream: Word,
) -> Result<Word, ObjectError> {
    if matches!(error, ReadError::UnexpectedEof) {
        return signal_end_of_file(ctx, stream);
    }
    if let ReadError::Object(error) = error {
        return Err(*error);
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::ReaderError {
        stream,
    }));
    Err(ObjectError::TypeError)
}

/// The character `argument` holds, or a `TYPE-ERROR`.
pub fn character_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Option<&HeapRootedWord>,
) -> Result<char, ObjectError> {
    let word = argument.ok_or(ObjectError::Layout)?.get();
    if let Some(ch) = word.as_character().and_then(char::from_u32) {
        return Ok(ch);
    }
    pending_type_error(ctx, runtime, word, "CHARACTER")?;
    Err(ObjectError::TypeError)
}

/// The function designator `argument` holds, or a `TYPE-ERROR`.
pub fn function_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Option<&HeapRootedWord>,
) -> Result<Word, ObjectError> {
    let word = argument.ok_or(ObjectError::Layout)?.get();
    if matches!(classify_object(ctx, word), ObjectRef::Symbol(_))
        || FunctionObject::try_from(word).is_ok()
    {
        return Ok(word);
    }
    pending_type_error(ctx, runtime, word, "FUNCTION")?;
    Err(ObjectError::TypeError)
}

/// The readtable `argument` names, defaulting to `*READTABLE*`.
pub fn readtable_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Option<&HeapRootedWord>,
) -> Result<Readtable, ObjectError> {
    let word = if let Some(argument) = argument {
        argument.get()
    } else {
        let value = live_special_value(ctx, runtime, "*READTABLE*").map(|value| value.get());
        value.or_else(|error| signal_reader_error(ctx, &error, Word::NIL))?
    };
    if readtablep(ctx, word) {
        return Ok(Readtable::from_word(word));
    }
    pending_type_error(ctx, runtime, word, "READTABLE")?;
    Err(ObjectError::TypeError)
}

/// Like [`readtable_argument`], but `NIL` names the standard readtable.
pub fn standard_readtable_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    argument: Option<&HeapRootedWord>,
) -> Result<Readtable, ObjectError> {
    if argument.is_some_and(|argument| argument.get() == Word::NIL) {
        return crate::readtable::standard_readtable_object(ctx, runtime);
    }
    readtable_argument(ctx, runtime, argument)
}
