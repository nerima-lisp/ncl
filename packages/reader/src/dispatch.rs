//! Dispatch macro character (`#`) handling.

mod array;
mod labels;
mod numbered;
mod read_eval;
mod suppressed;
mod user;
mod vector;

use std::path::Path;

use ncl_object::{
    HeapRootedWord, HeapRootedWords, Local, ObjectRef, Runtime, Scope, ThreadContext, Word, car,
    cdr, classify_object, make_complex, make_string, make_structure, make_symbol,
    simple_vector_length, simple_vector_ref, string_length, string_ref, symbol_name,
};
use numbered::read_numeric_dispatch;
use suppressed::skip_dispatch;
pub use user::read_user_dispatch;
use user::{call_sub_function, user_sub_function};
use vector::{read_bit_vector, read_vector};

use crate::error::ReadError;
use crate::features::feature_present;
use crate::input::CharSource;
use crate::number::parse_rational;
use crate::reader::{
    Datum, ReadOptions, ReadSuppression, ReaderLabels, is_read_suppressed, proper_list, read_form,
    read_list, read_nested_datum, read_quoted,
};
use crate::readtable::readtable_from_word;
use crate::string_argument::string_characters;
use crate::token::{Token, read_token_chars, refresh_dynamic_reader_options};

pub fn read_sharp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Option<Datum>, ReadError> {
    let Some(sub) = source.read_char(ctx, runtime)? else {
        return Err(ReadError::UnexpectedEof);
    };
    if sub.is_ascii_digit() {
        source.unread_char(sub);
        return read_numeric_dispatch(ctx, runtime, source, opts, rt, labels);
    }
    if let Some(function) = user_sub_function(ctx, rt, sub)? {
        return call_sub_function(ctx, runtime, source, function, sub, Word::NIL)
            .map(|form| form.map(Datum::delimited));
    }
    if matches!(sub, '+' | '-') {
        return read_feature_conditional(ctx, runtime, source, opts, rt, labels, sub == '+');
    }
    if sub == '|' {
        return read_block_comment(ctx, runtime, source).map(|()| None);
    }
    if is_read_suppressed(ctx, runtime, opts)? {
        return skip_dispatch(ctx, runtime, source, opts, rt, labels, sub);
    }
    let form = match sub {
        '\'' => read_quoted(ctx, runtime, source, opts, rt, labels, "FUNCTION")?,
        '(' => read_vector(ctx, runtime, source, opts, rt, labels, None)?,
        '*' => read_bit_vector(ctx, runtime, source, opts, rt, None)?,
        ':' => read_uninterned(ctx, runtime, source, rt)?,
        '.' => read_eval::read_eval_dispatch(ctx, runtime, source, opts, rt, labels)?,
        '\\' => read_character(ctx, runtime, source)?,
        'b' | 'B' => read_radix(ctx, runtime, source, rt, 2)?,
        'o' | 'O' => read_radix(ctx, runtime, source, rt, 8)?,
        'x' | 'X' => read_radix(ctx, runtime, source, rt, 16)?,
        'd' | 'D' => read_radix(ctx, runtime, source, rt, 10)?,
        'c' | 'C' => read_complex(ctx, runtime, source, opts, rt, labels)?,
        'a' | 'A' => return Err(ReadError::ArraySyntax),
        's' | 'S' => read_structure(ctx, runtime, source, opts, rt, labels)?,
        'p' | 'P' => read_pathname(ctx, runtime, source, opts, rt, labels)?,
        other => return Err(ReadError::UndefinedDispatchMacro(other)),
    };
    Ok(Some(Datum::delimited(form)))
}

/// Read a `#P` pathname literal from its namestring.
fn read_pathname(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Word, ReadError> {
    let Some(namestring) = read_form(ctx, runtime, source, opts, rt, labels)? else {
        return Err(ReadError::UnexpectedEof);
    };
    if !matches!(classify_object(ctx, namestring), ObjectRef::String(_)) {
        return Err(ReadError::PathnameSyntax);
    }
    let namestring = (0..string_length(ctx, namestring)?)
        .map(|index| string_ref(ctx, namestring, index))
        .collect::<Result<String, _>>()?;
    ncl_lib_pathnames::from_host_path(ctx, runtime, Path::new(&namestring)).map_err(Into::into)
}

/// Read a `#S(name slot value ...)` structure literal. The slot names are string
/// designators, and the pairs follow the keyword argument rules a constructor
/// call would (CLHS 2.4.8.13): the leftmost of two equal keys counts, and
/// `:allow-other-keys` admits unknown ones.
fn read_structure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Word, ReadError> {
    if source.read_char(ctx, runtime)? != Some('(') {
        return Err(ReadError::StructureSyntax);
    }
    let form = read_list(ctx, runtime, source, opts, rt, labels)?;
    let mut scope = Scope::new(ctx);
    let form: ncl_object::Handle<'_, Word> = scope.root(Local::from_word(form));
    let fields = proper_list(scope.context(), scope.get(form).as_word())?
        .ok_or(ReadError::StructureSyntax)?
        .into_iter()
        .map(Local::from_word)
        .collect::<Vec<Local<'_>>>();
    let fields = scope.root_many(&fields);
    let name = *fields
        .as_slice()
        .first()
        .ok_or(ReadError::StructureSyntax)?;
    let name_word = scope.get(name).as_word();
    if !matches!(
        classify_object(scope.context(), name_word),
        ObjectRef::Symbol(_)
    ) {
        return Err(ReadError::StructureSyntax);
    }
    let layout = runtime
        .structure_layout_for_symbol(scope.context(), name_word)
        .ok_or(ReadError::StructureSyntax)?;
    let class_word = runtime
        .structure_class(scope.context_mut(), layout)
        .ok_or(ReadError::StructureSyntax)?;
    let class: ncl_object::Handle<'_, Word> = scope.root(Local::from_word(class_word));
    let slots = simple_vector_ref(scope.context(), scope.get(class).as_word(), 4)?;
    let slot_count = simple_vector_length(scope.context(), slots)?;
    let values = HeapRootedWords::new(scope.context(), &vec![Word::NIL; slot_count])?;
    let mut allow_other_keys = None;
    let mut unknown_key = false;
    let mut seen = vec![false; slot_count];
    let mut index = 1;
    while index < fields.len() {
        let key = *fields
            .as_slice()
            .get(index)
            .ok_or(ReadError::StructureSyntax)?;
        let value = *fields
            .as_slice()
            .get(index + 1)
            .ok_or(ReadError::StructureSyntax)?;
        let key_word = scope.get(key).as_word();
        let key_name = designated_name(scope.context(), key_word)?;
        if key_name == "ALLOW-OTHER-KEYS" {
            let allowed = scope.get(value).as_word() != Word::NIL;
            allow_other_keys.get_or_insert(allowed);
        }
        let mut found = None;
        for slot_index in 0..slot_count {
            let descriptor = simple_vector_ref(scope.context(), slots, slot_index)?;
            let slot_name = simple_vector_ref(scope.context(), descriptor, 0)?;
            if symbol_text(scope.context(), slot_name)? == key_name {
                found = Some(slot_index);
                break;
            }
        }
        index += 2;
        let Some(slot_index) = found else {
            unknown_key |= key_name != "ALLOW-OTHER-KEYS";
            continue;
        };
        let seen = seen.get_mut(slot_index).ok_or(ReadError::StructureSyntax)?;
        if std::mem::replace(seen, true) {
            continue;
        }
        values
            .get(slot_index)
            .ok_or(ReadError::StructureSyntax)?
            .set(scope.get(value).as_word());
    }
    if unknown_key && allow_other_keys != Some(true) {
        return Err(ReadError::StructureSyntax);
    }
    let values = values.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    Ok(make_structure(
        scope.context_mut(),
        runtime,
        layout,
        &values,
    )?)
}

/// The name a string designator stands for.
fn designated_name(ctx: &ThreadContext, designator: Word) -> Result<String, ReadError> {
    if let Some(character) = designator.as_character().and_then(char::from_u32) {
        return Ok(character.to_string());
    }
    if let Some(string) = string_characters(ctx, designator)? {
        return Ok(string);
    }
    if matches!(classify_object(ctx, designator), ObjectRef::Symbol(_)) {
        return symbol_text(ctx, designator);
    }
    Err(ReadError::StructureSyntax)
}

/// The name of a symbol as a Rust string.
pub fn symbol_text(ctx: &ThreadContext, symbol: Word) -> Result<String, ReadError> {
    let name = symbol_name(ctx, symbol)?;
    let length = string_length(ctx, name)?;
    Ok((0..length)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()?)
}

/// Read a `#:` uninterned symbol literal.
fn read_uninterned(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    rt: &ncl_object::HeapRootedWord,
) -> Result<Word, ReadError> {
    let Some(token) = read_token_chars(ctx, runtime, source, rt)? else {
        return Err(ReadError::UnexpectedEof);
    };
    if token
        .characters()
        .iter()
        .any(|c| c.character() == ':' && !c.is_escaped())
    {
        let text = token.characters().iter().map(|c| c.character()).collect();
        return Err(ReadError::InvalidSymbolToken(text));
    }
    let case = readtable_from_word(rt.get())?.case_mode(ctx)?;
    let range = 0..token.characters().len();
    let name = token.fold_name(&range, case);
    let name_word = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
    let name_word = HeapRootedWord::new(ctx, name_word)?;
    Ok(make_symbol(ctx, runtime, name_word.get())?)
}

/// Read a `#+` or `#-` conditional, producing the form it selects.
///
/// The feature expression is read in the `KEYWORD` package (CLHS 2.4.8.17).
fn read_feature_conditional(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
    positive: bool,
) -> Result<Option<Datum>, ReadError> {
    let mut feature_options = opts.clone();
    feature_options.set_read_suppression(ReadSuppression::Keep);
    feature_options.set_current_package("KEYWORD")?;
    let Some(expression) = read_form(ctx, runtime, source, &feature_options, rt, labels)? else {
        return Err(ReadError::InvalidFeatureExpression);
    };
    let expression = HeapRootedWord::new(ctx, expression)?;
    refresh_dynamic_reader_options(ctx, runtime, opts)?;
    if feature_present(ctx, runtime, expression.get())? != positive {
        let mut suppressed = opts.clone();
        suppressed.set_read_suppression(ReadSuppression::Discard);
        if read_form(ctx, runtime, source, &suppressed, rt, labels)?.is_none() {
            return Err(ReadError::UnexpectedEof);
        }
        return Ok(None);
    }
    read_nested_datum(ctx, runtime, source, opts, rt, labels)?
        .map(Some)
        .ok_or(ReadError::UnexpectedEof)
}

/// Skip a (possibly nested) `#| ... |#` block comment.
fn read_block_comment(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
) -> Result<(), ReadError> {
    let mut depth = 1_u32;
    while depth > 0 {
        let Some(c) = source.read_char(ctx, runtime)? else {
            return Err(ReadError::UnexpectedEof);
        };
        if c == '#' && source.peek_char(ctx, runtime)? == Some('|') {
            source.read_char(ctx, runtime)?;
            depth += 1;
        } else if c == '|' && source.peek_char(ctx, runtime)? == Some('#') {
            source.read_char(ctx, runtime)?;
            depth -= 1;
        }
    }
    Ok(())
}

/// Read a `#\` character literal.
fn read_character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
) -> Result<Word, ReadError> {
    let Some(first) = source.read_char(ctx, runtime)? else {
        return Err(ReadError::InvalidCharacter);
    };
    if !first.is_alphabetic() {
        return Ok(Word::character(u32::from(first)));
    }
    let mut name = String::new();
    name.push(first);
    while let Some(c) = source.peek_char(ctx, runtime)? {
        if c.is_alphanumeric() || c == '-' {
            name.push(c);
            source.read_char(ctx, runtime)?;
        } else {
            break;
        }
    }
    let code = match name.to_ascii_uppercase().as_str() {
        "SPACE" => 0x20,
        "NEWLINE" | "LINEFEED" => 0x0A,
        "TAB" => 0x09,
        "RETURN" => 0x0D,
        "PAGE" => 0x0C,
        "BACKSPACE" => 0x08,
        "RUBOUT" | "DELETE" => 0x7F,
        "NULL" => 0x00,
        "ESCAPE" | "ALTMODE" => 0x1B,
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(single), None) => u32::from(single),
                _ => return Err(ReadError::UnknownCharacterName(name)),
            }
        }
    };
    Ok(Word::character(code))
}

/// Read an integer or ratio token in a fixed radix (used by `#x`, `#b`, `#o`,
/// `#nR`).
fn read_radix(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    rt: &ncl_object::HeapRootedWord,
    base: u32,
) -> Result<Word, ReadError> {
    if !(2..=36).contains(&base) {
        return Err(ReadError::InvalidBase(base));
    }
    let token = read_token_chars(ctx, runtime, source, rt)?;
    let characters = token.as_ref().map(Token::characters).unwrap_or_default();
    let text = characters.iter().map(|c| c.character()).collect::<Vec<_>>();
    if token.as_ref().is_some_and(Token::has_escape) {
        return Err(ReadError::InvalidNumber(text.iter().collect()));
    }
    parse_rational(ctx, runtime, &text, base)?
        .ok_or_else(|| ReadError::InvalidNumber(text.iter().collect()))
}

/// Read a `#c(real imag)` complex literal. A rational with a zero imaginary part
/// is its real part (CLHS 12.1.5.3).
fn read_complex(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    source: &mut dyn CharSource,
    opts: &ReadOptions,
    rt: &ncl_object::HeapRootedWord,
    labels: &mut ReaderLabels,
) -> Result<Word, ReadError> {
    let form = read_form(ctx, runtime, source, opts, rt, labels)?;
    let list = form.ok_or(ReadError::UnexpectedEof)?;
    if !list.is_cons() {
        return Err(ReadError::InvalidNumber(
            "expected a list in complex literal".to_owned(),
        ));
    }
    let real = car(ctx, list)?;
    let rest = cdr(ctx, list)?;
    let imag = if rest == Word::NIL {
        Word::fixnum(0)
    } else {
        car(ctx, rest)?
    };
    let rational = matches!(
        classify_object(ctx, real),
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_)
    );
    if rational && imag == Word::fixnum(0) {
        return Ok(real);
    }
    Ok(make_complex(ctx, runtime, real, imag)?.into())
}
