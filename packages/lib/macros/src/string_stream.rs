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

/// The parsed `(var [string-form] {keyword value}*)` of `WITH-OUTPUT-TO-STRING`.
struct OutputSpec {
    variable: Word,
    /// The form that yields the destination string; a literal `NIL` is absent.
    string: Option<Word>,
    /// The `:element-type` forms, which are evaluated for their effects only:
    /// every string stream accepts all characters.
    element_types: Vec<Word>,
}

fn output_spec(ctx: &mut ThreadContext, runtime: &Runtime, spec: Word) -> Result<OutputSpec> {
    let spec = elements(ctx, spec)?;
    let (&variable, mut options) = spec.split_first().ok_or(ObjectError::Layout)?;
    if !matches!(classify_object(ctx, variable), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    let mut string = None;
    if let Some((&value, rest)) = options.split_first()
        && !is_keyword_symbol(ctx, runtime, value)?
    {
        string = (value != Word::NIL).then_some(value);
        options = rest;
    }

    let mut element_types = Vec::new();
    let mut allow_other_keys = false;
    let mut unknown_keyword = false;
    for option in options.chunks(2) {
        let &[key, value] = option else {
            return Err(ObjectError::TypeError);
        };
        if is_keyword(ctx, runtime, key, "ELEMENT-TYPE")? {
            element_types.push(value);
        } else if is_keyword(ctx, runtime, key, "ALLOW-OTHER-KEYS")? {
            allow_other_keys |= value != Word::NIL;
        } else {
            if !is_keyword_symbol(ctx, runtime, key)? {
                ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
                return Err(ObjectError::TypeError);
            }
            unknown_keyword = true;
        }
    }
    if unknown_keyword && !allow_other_keys {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
        return Err(ObjectError::TypeError);
    }
    Ok(OutputSpec {
        variable,
        string,
        element_types,
    })
}

/// Hold the body forms at `1..end` as one form, without the declarations they
/// start with, and count those declarations.
fn rooted_held_body(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
    end: usize,
) -> Result<(usize, usize)> {
    let forms = held.iter().take(end).skip(1).map(HeapRootedWord::get);
    let declarations = crate::iteration::leading_declaration_count(ctx, runtime, forms)?;
    let forms = (1 + declarations..end).collect::<Vec<_>>();
    let body = rooted_held_form(ctx, runtime, held, "PROGN", &forms)?;
    Ok((declarations, body))
}

/// Hold `(operator bindings declaration* body)`, so that the declarations a
/// body starts with apply to the stream variable.
fn rooted_held_binding(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
    operator: &str,
    bindings: usize,
    declarations: usize,
    body: usize,
) -> Result<usize> {
    let mut parts = vec![bindings];
    parts.extend(1..=declarations);
    parts.push(body);
    rooted_held_form(ctx, runtime, held, operator, &parts)
}

/// Hold `(MAP NIL (LAMBDA (char) (VECTOR-PUSH-EXTEND char string)) output)`.
fn rooted_held_append(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut HeapRootedWords,
    string: usize,
    output: usize,
) -> Result<usize> {
    let character = rooted_held_variable(ctx, runtime, held)?;
    let parameters = rooted_held_list(ctx, runtime, held, &[character])?;
    let push = rooted_held_form(
        ctx,
        runtime,
        held,
        "VECTOR-PUSH-EXTEND",
        &[character, string],
    )?;
    let function = rooted_held_form(ctx, runtime, held, "LAMBDA", &[parameters, push])?;
    let no_result = held.len();
    held.push(ctx, Word::NIL)?;
    rooted_held_form(ctx, runtime, held, "MAP", &[no_result, function, output])
}

/// Expand `WITH-OUTPUT-TO-STRING`.
///
/// Without a string the form returns the text written to the stream. With one
/// it returns the values of the body, and the text is appended to that string
/// as if by `VECTOR-PUSH-EXTEND` when control leaves the body, normally or not
/// (CLHS `WITH-OUTPUT-TO-STRING`).
fn expand_output(ctx: &mut ThreadContext, runtime: &Runtime, values: &[HeapRootedWord]) -> Result {
    let spec = values.first().ok_or(ObjectError::TypeError)?.get();
    let spec = output_spec(ctx, runtime, spec)?;

    let mut held = HeapRootedWords::default();
    for value in values {
        held.push(ctx, value.get())?;
    }
    let body_end = held.len();
    let variable = held.len();
    held.push(ctx, spec.variable)?;
    let string = held.len();
    held.push(ctx, spec.string.unwrap_or(Word::NIL))?;
    let mut creation = Vec::with_capacity(spec.element_types.len() + 1);
    for element_type in spec.element_types {
        creation.push(held.len());
        held.push(ctx, element_type)?;
    }

    let mut stream = rooted_held_form(ctx, runtime, &mut held, "MAKE-STRING-OUTPUT-STREAM", &[])?;
    if !creation.is_empty() {
        creation.push(stream);
        stream = rooted_held_form(ctx, runtime, &mut held, "PROGN", &creation)?;
    }
    let stream_binding = rooted_held_list(ctx, runtime, &mut held, &[variable, stream])?;
    let (declarations, body) = rooted_held_body(ctx, runtime, &mut held, body_end)?;
    let output = rooted_held_form(
        ctx,
        runtime,
        &mut held,
        "GET-OUTPUT-STREAM-STRING",
        &[variable],
    )?;
    let expansion = if spec.string.is_some() {
        let target = rooted_held_variable(ctx, runtime, &mut held)?;
        let target_binding = rooted_held_list(ctx, runtime, &mut held, &[target, string])?;
        let bindings =
            rooted_held_list(ctx, runtime, &mut held, &[target_binding, stream_binding])?;
        let append = rooted_held_append(ctx, runtime, &mut held, target, output)?;
        let protected =
            rooted_held_form(ctx, runtime, &mut held, "UNWIND-PROTECT", &[body, append])?;
        rooted_held_binding(
            ctx,
            runtime,
            &mut held,
            "LET*",
            bindings,
            declarations,
            protected,
        )?
    } else {
        let bindings = rooted_held_list(ctx, runtime, &mut held, &[stream_binding])?;
        let result = rooted_held_form(ctx, runtime, &mut held, "PROGN", &[body, output])?;
        rooted_held_binding(
            ctx,
            runtime,
            &mut held,
            "LET",
            bindings,
            declarations,
            result,
        )?
    };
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
        for binding in [
            [string_variable, string_index],
            [start_variable, start_index],
        ] {
            bindings.push(rooted_held_list(ctx, runtime, &mut held, &binding)?);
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
    let (declarations, body) = rooted_held_body(ctx, runtime, &mut held, values.len())?;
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
    let expansion = rooted_held_binding(
        ctx,
        runtime,
        &mut held,
        operator,
        bindings,
        declarations,
        body,
    )?;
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
