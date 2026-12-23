//! Expanders for the string stream convenience macros.

use crate::{elements, fresh_symbol, list, symbol};
use ncl_object::{
    BuiltinArgs, HeapRootedWord, HeapRootedWords, LispError, MultipleValues, ObjectError,
    ObjectRef, ProgramError, Runtime, ThreadContext, Word, classify_object, symbol_package,
};

type Result<T = Word> = std::result::Result<T, ObjectError>;

fn form(ctx: &mut ThreadContext, runtime: &Runtime, name: &str, args: &[Word]) -> Result {
    ncl_object::with_roots(ctx, args, |ctx, roots| {
        let operator = symbol(ctx, runtime, name)?;
        let mut values = Vec::with_capacity(roots.len() + 1);
        values.push(operator);
        values.extend(roots.iter().map(|value| **value));
        list(ctx, runtime, &values)
    })
}

fn is_keyword(ctx: &ThreadContext, runtime: &Runtime, word: Word, expected: &str) -> Result<bool> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(false);
    };
    let Some(keyword_package) = runtime.find_package(ctx, "KEYWORD") else {
        return Ok(false);
    };
    if symbol_package(ctx, symbol)? != keyword_package {
        return Ok(false);
    }
    let name = ncl_object::symbol_name(ctx, symbol)?;
    let actual = (0..ncl_object::string_length(ctx, name)?)
        .map(|index| ncl_object::string_ref(ctx, name, index))
        .collect::<std::result::Result<String, _>>()?;
    Ok(actual == expected)
}

fn is_keyword_symbol(ctx: &ThreadContext, runtime: &Runtime, word: Word) -> Result<bool> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(false);
    };
    let Some(keyword_package) = runtime.find_package(ctx, "KEYWORD") else {
        return Ok(false);
    };
    Ok(symbol_package(ctx, symbol)? == keyword_package)
}

fn quoted_symbol_name(ctx: &mut ThreadContext, value: Word) -> Result<Option<String>> {
    let Ok(parts) = elements(ctx, value) else {
        return Ok(None);
    };
    if parts.len() != 2 {
        return Ok(None);
    }
    let Some(operator) = parts
        .first()
        .copied()
        .map(|part| classify_object(ctx, part))
    else {
        return Ok(None);
    };
    let ObjectRef::Symbol(operator) = operator else {
        return Ok(None);
    };
    let operator_name = ncl_object::symbol_name(ctx, operator)?;
    let operator_name = (0..ncl_object::string_length(ctx, operator_name)?)
        .map(|index| ncl_object::string_ref(ctx, operator_name, index))
        .collect::<std::result::Result<String, _>>()?;
    if operator_name != "QUOTE" {
        return Ok(None);
    }
    let Some(symbol) = parts.get(1).copied().map(|part| classify_object(ctx, part)) else {
        return Ok(None);
    };
    let ObjectRef::Symbol(symbol) = symbol else {
        return Ok(None);
    };
    let name = ncl_object::symbol_name(ctx, symbol)?;
    Ok(Some(
        (0..ncl_object::string_length(ctx, name)?)
            .map(|index| ncl_object::string_ref(ctx, name, index))
            .collect::<std::result::Result<String, _>>()?,
    ))
}

fn rooted_held_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
    name: &str,
    indexes: &[usize],
) -> Result<usize> {
    let args = indexes
        .iter()
        .map(|index| {
            held.get(*index)
                .map(HeapRootedWord::get)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<Vec<_>>>()?;
    let value = form(ctx, runtime, name, &args)?;
    held.push(ctx, value)?;
    Ok(held.len() - 1)
}

fn rooted_held_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
    indexes: &[usize],
) -> Result<usize> {
    let values = indexes
        .iter()
        .map(|index| {
            held.get(*index)
                .map(HeapRootedWord::get)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<Vec<_>>>()?;
    let value = list(ctx, runtime, &values)?;
    held.push(ctx, value)?;
    Ok(held.len() - 1)
}

fn rooted_held_variable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
) -> Result<usize> {
    let variable = fresh_symbol(ctx, runtime)?;
    held.push(ctx, variable)?;
    Ok(held.len() - 1)
}

fn expand_output(ctx: &mut ThreadContext, runtime: &Runtime, values: &[HeapRootedWord]) -> Result {
    let spec = elements(ctx, values.first().ok_or(ObjectError::TypeError)?.get())?;
    let variable = spec.first().copied().ok_or(ObjectError::Layout)?;
    if !matches!(classify_object(ctx, variable), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }

    let mut initial_string = Word::NIL;
    let mut has_initial_string = false;
    let mut allow_other_keys = false;
    let mut unknown_keyword = false;
    let mut cursor = 1;
    if let Some(value) = spec.get(cursor).copied()
        && !is_keyword_symbol(ctx, runtime, value)?
    {
        initial_string = value;
        has_initial_string = true;
        cursor += 1;
    }
    while cursor < spec.len() {
        let key = *spec.get(cursor).ok_or(ObjectError::Layout)?;
        let value = *spec.get(cursor + 1).ok_or(ObjectError::TypeError)?;
        if is_keyword(ctx, runtime, key, "ELEMENT-TYPE")? {
            if !has_initial_string
                && (value == Word::NIL
                    || quoted_symbol_name(ctx, value)?
                        .is_some_and(|name| name != "CHARACTER" && name != "T"))
            {
                return Err(ObjectError::TypeError);
            }
        } else if is_keyword(ctx, runtime, key, "ALLOW-OTHER-KEYS")? {
            allow_other_keys |= value != Word::NIL;
        } else {
            if !is_keyword_symbol(ctx, runtime, key)? {
                ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
                return Err(ObjectError::TypeError);
            }
            unknown_keyword = true;
        }
        cursor += 2;
    }
    if unknown_keyword && !allow_other_keys {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }

    let mut held = HeapRootedWords::default();
    for value in values {
        held.push(ctx, value.get())?;
    }
    let body_end = held.len();
    let variable_index = held.len();
    held.push(ctx, variable)?;
    let initial_string_index = held.len();
    held.push(ctx, initial_string)?;
    let stream = rooted_held_form(ctx, runtime, &mut held, "MAKE-STRING-OUTPUT-STREAM", &[])?;
    let binding = rooted_held_list(ctx, runtime, &mut held, &[variable_index, stream])?;
    let bindings = rooted_held_list(ctx, runtime, &mut held, &[binding])?;
    let body = rooted_held_form(
        ctx,
        runtime,
        &mut held,
        "LOCALLY",
        &(1..body_end).collect::<Vec<_>>(),
    )?;
    let body = if has_initial_string {
        let write_initial = rooted_held_form(
            ctx,
            runtime,
            &mut held,
            "WRITE-STRING",
            &[initial_string_index, variable_index],
        )?;
        rooted_held_form(ctx, runtime, &mut held, "PROGN", &[write_initial, body])?
    } else {
        body
    };
    let output = rooted_held_form(
        ctx,
        runtime,
        &mut held,
        "GET-OUTPUT-STREAM-STRING",
        &[variable_index],
    )?;
    let result = rooted_held_form(ctx, runtime, &mut held, "PROGN", &[body, output])?;
    let expansion = rooted_held_form(ctx, runtime, &mut held, "LET", &[bindings, result])?;
    held.get(expansion)
        .map(HeapRootedWord::get)
        .ok_or(ObjectError::Layout)
}

#[expect(
    clippy::too_many_lines,
    reason = "the input-stream expander validates options and builds the cursor binding sequence"
)]
fn expand_input(ctx: &mut ThreadContext, runtime: &Runtime, values: &[HeapRootedWord]) -> Result {
    let spec = values.first().ok_or(ObjectError::TypeError)?.get();
    let raw_spec_parts = elements(ctx, spec)?;
    let spec_parts = HeapRootedWords::new(ctx, &raw_spec_parts)?;
    let input_values = values.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let mut held = HeapRootedWords::new(ctx, &input_values)?;
    let variable_index = held.len();
    held.push(ctx, spec_parts.first().ok_or(ObjectError::TypeError)?.get())?;
    let string_index = held.len();
    let default_string = ncl_object::make_string(ctx, runtime, &[])?;
    let string = spec_parts
        .get(1)
        .map_or(default_string, HeapRootedWord::get);
    held.push(ctx, string)?;
    if !matches!(
        classify_object(
            ctx,
            held.get(variable_index).ok_or(ObjectError::Layout)?.get()
        ),
        ObjectRef::Symbol(_)
    ) {
        return Err(ObjectError::TypeError);
    }
    let start_index = held.len();
    held.push(ctx, Word::NIL)?;
    let end_index = held.len();
    held.push(ctx, Word::NIL)?;
    let index_index = held.len();
    held.push(ctx, Word::NIL)?;

    let mut has_start = false;
    let mut has_end = false;
    let mut has_index = false;
    let mut allow_other_keys = false;
    let mut unknown_keyword = false;
    let mut cursor = 2;
    while cursor < spec_parts.len() {
        let key = spec_parts.get(cursor).ok_or(ObjectError::Layout)?.get();
        let value = spec_parts
            .get(cursor + 1)
            .ok_or(ObjectError::TypeError)?
            .get();
        if is_keyword(ctx, runtime, key, "START")? {
            if has_start {
                return Err(ObjectError::TypeError);
            }
            has_start = true;
            held.get(start_index).ok_or(ObjectError::Layout)?.set(value);
        } else if is_keyword(ctx, runtime, key, "END")? {
            if has_end {
                return Err(ObjectError::TypeError);
            }
            has_end = true;
            held.get(end_index).ok_or(ObjectError::Layout)?.set(value);
        } else if is_keyword(ctx, runtime, key, "ALLOW-OTHER-KEYS")? {
            allow_other_keys |= value != Word::NIL;
        } else if is_keyword(ctx, runtime, key, "INDEX")? {
            if has_index {
                return Err(ObjectError::TypeError);
            }
            has_index = true;
            held.get(index_index).ok_or(ObjectError::Layout)?.set(value);
        } else {
            if !is_keyword_symbol(ctx, runtime, key)? {
                ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
                return Err(ObjectError::TypeError);
            }
            unknown_keyword = true;
        }
        cursor += 2;
    }
    if unknown_keyword && !allow_other_keys {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }

    if !has_start {
        held.get(start_index)
            .ok_or(ObjectError::Layout)?
            .set(Word::fixnum(0));
    }
    // `FILE-POSITION` counts from `:start` and `:index` from the string's first
    // character, so the start is kept in a variable when both are given.
    let keeps_start = has_index && has_start;
    let mut bindings = Vec::new();
    let (string_form, start_form) = if keeps_start {
        let string_variable = rooted_held_variable(ctx, runtime, &mut held)?;
        let start_variable = rooted_held_variable(ctx, runtime, &mut held)?;
        for (variable, value) in [
            (string_variable, string_index),
            (start_variable, start_index),
        ] {
            bindings.push(rooted_held_list(
                ctx,
                runtime,
                &mut held,
                &[variable, value],
            )?);
        }
        (string_variable, start_variable)
    } else {
        (string_index, start_index)
    };
    let mut stream_indexes = vec![string_form];
    if has_start || has_end {
        stream_indexes.push(start_form);
    }
    if has_end {
        stream_indexes.push(end_index);
    }
    let stream = rooted_held_form(
        ctx,
        runtime,
        &mut held,
        "MAKE-STRING-INPUT-STREAM",
        &stream_indexes,
    )?;
    bindings.push(rooted_held_list(
        ctx,
        runtime,
        &mut held,
        &[variable_index, stream],
    )?);
    let bindings = rooted_held_list(ctx, runtime, &mut held, &bindings)?;
    let body = rooted_held_form(
        ctx,
        runtime,
        &mut held,
        "LOCALLY",
        &(1..values.len()).collect::<Vec<_>>(),
    )?;
    let body = if has_index {
        let mut position =
            rooted_held_form(ctx, runtime, &mut held, "FILE-POSITION", &[variable_index])?;
        if keeps_start {
            position = rooted_held_form(ctx, runtime, &mut held, "+", &[start_form, position])?;
        }
        let update = rooted_held_form(ctx, runtime, &mut held, "SETF", &[index_index, position])?;
        rooted_held_form(
            ctx,
            runtime,
            &mut held,
            "MULTIPLE-VALUE-PROG1",
            &[body, update],
        )?
    } else {
        body
    };
    let operator = if keeps_start { "LET*" } else { "LET" };
    let expansion = rooted_held_form(ctx, runtime, &mut held, operator, &[bindings, body])?;
    held.get(expansion)
        .map(HeapRootedWord::get)
        .ok_or(ObjectError::Layout)
}

fn arguments(ctx: &mut ThreadContext, form: Word) -> Result<HeapRootedWords> {
    let mut values = elements(ctx, form)?;
    if values.is_empty() {
        return Err(ObjectError::TypeError);
    }
    values.remove(0);
    HeapRootedWords::new(ctx, &values)
}

pub fn expand_output_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    let form = args.required(0)?;
    let arguments = arguments(ctx, form)?;
    expand_output(ctx, runtime, arguments.as_slice())
}

pub fn expand_input_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    let form = args.required(0)?;
    let arguments = arguments(ctx, form)?;
    expand_input(ctx, runtime, arguments.as_slice())
}
