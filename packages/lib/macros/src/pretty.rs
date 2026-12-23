//! `PPRINT-LOGICAL-BLOCK` and its local operators. The runtime half is
//! registered by `ncl-printer`.

use ncl_object::{
    BuiltinArgs, HeapRootedWord, HeapRootedWords, LispError, MultipleValues, ObjectError,
    ObjectRef, ProgramError, Runtime, ThreadContext, Word, car, classify_object, make_string,
    string_length, string_ref, symbol_name,
};

use crate::{elements, fresh_symbol, list, symbol};

type Result<T = Word> = std::result::Result<T, ObjectError>;

const BLOCK_NAME: &str = "NCL-EXT::%PPRINT-BLOCK";

/// `(head . args)`, rooted.
fn form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    head: &str,
    args: &[&HeapRootedWord],
) -> Result<HeapRootedWord> {
    let head = symbol(ctx, runtime, head)?;
    let head = HeapRootedWord::new(ctx, head)?;
    let mut words = vec![head.get()];
    words.extend(args.iter().map(|arg| arg.get()));
    let list_word = list(ctx, runtime, &words)?;
    HeapRootedWord::new(ctx, list_word)
}

fn rooted_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    items: &[&HeapRootedWord],
) -> Result<HeapRootedWord> {
    let words = items.iter().map(|item| item.get()).collect::<Vec<_>>();
    let list_word = list(ctx, runtime, &words)?;
    HeapRootedWord::new(ctx, list_word)
}

fn rooted_symbol(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<HeapRootedWord> {
    let word = symbol(ctx, runtime, name)?;
    HeapRootedWord::new(ctx, word)
}

fn keyword_name(ctx: &ThreadContext, word: Word) -> Result<String> {
    let ObjectRef::Symbol(word) = classify_object(ctx, word) else {
        return Err(ObjectError::TypeError);
    };
    let name = symbol_name(ctx, word)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect()
}

const fn unknown_keyword(ctx: &mut ThreadContext) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
    ObjectError::TypeError
}

/// `(pprint-logical-block (stream-symbol object &key prefix per-line-prefix suffix) . body)`
/// becomes a call of the runtime block over `(lambda (stream) body)`, with the
/// stream variable rebound and `%PPRINT-BLOCK` around the body.
fn expand_logical_block(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    parts: &HeapRootedWords,
) -> Result {
    let spec = elements(ctx, parts.first().ok_or(ObjectError::TypeError)?.get())?;
    let spec = HeapRootedWords::new(ctx, &spec)?;
    let designator = spec.first().ok_or(ObjectError::TypeError)?;
    let object = spec.get(1).ok_or(ObjectError::TypeError)?;
    if !matches!(classify_object(ctx, designator.get()), ObjectRef::Symbol(_))
        && designator.get() != Word::NIL
        && designator.get() != Word::TRUE
    {
        return Err(ObjectError::TypeError);
    }

    let empty = make_string(ctx, runtime, &[])?;
    let empty = HeapRootedWord::new(ctx, empty)?;
    let prefix = HeapRootedWord::new(ctx, empty.get())?;
    let per_line = HeapRootedWord::new(ctx, Word::NIL)?;
    let suffix = HeapRootedWord::new(ctx, empty.get())?;
    let mut has_prefix = false;
    let mut has_per_line = false;
    let mut cursor = 2;
    while cursor < spec.as_slice().len() {
        let key = spec.get(cursor).ok_or(ObjectError::Layout)?.get();
        let value = spec.get(cursor + 1).ok_or(ObjectError::TypeError)?.get();
        match keyword_name(ctx, key)?.as_str() {
            "PREFIX" => {
                has_prefix = true;
                prefix.set(value);
            }
            "PER-LINE-PREFIX" => {
                has_per_line = true;
                per_line.set(value);
            }
            "SUFFIX" => suffix.set(value),
            _ => return Err(unknown_keyword(ctx)), // check-added-lines: allow(wildcard) reject them
        }
        cursor += 2;
    }
    if has_prefix && has_per_line {
        return Err(ObjectError::TypeError);
    }

    let variable = match designator.get() {
        Word::NIL => rooted_symbol(ctx, runtime, "*STANDARD-OUTPUT*")?,
        Word::TRUE => rooted_symbol(ctx, runtime, "*TERMINAL-IO*")?,
        other => HeapRootedWord::new(ctx, other)?,
    };
    let parameter = fresh_symbol(ctx, runtime)?;
    let parameter = HeapRootedWord::new(ctx, parameter)?;
    let binding = rooted_list(ctx, runtime, &[&variable, &parameter])?;
    let bindings = rooted_list(ctx, runtime, &[&binding])?;
    let name = rooted_symbol(ctx, runtime, BLOCK_NAME)?;
    let declare = rooted_symbol(ctx, runtime, "DECLARE")?;
    let mut declarations = 0;
    for part in parts.as_slice().iter().skip(1) {
        if !part.get().is_cons() || car(ctx, part.get())? != declare.get() {
            break;
        }
        declarations += 1;
    }
    let mut block = vec![&name];
    block.extend(parts.as_slice().iter().skip(1 + declarations));
    let block = form(ctx, runtime, "BLOCK", &block)?;
    let mut body = vec![&bindings];
    body.extend(parts.as_slice().iter().skip(1).take(declarations));
    body.push(&block);
    let body = form(ctx, runtime, "LET", &body)?;
    let parameters = rooted_list(ctx, runtime, &[&parameter])?;
    let lambda = form(ctx, runtime, "LAMBDA", &[&parameters, &body])?;
    let function = form(ctx, runtime, "FUNCTION", &[&lambda])?;
    Ok(form(
        ctx,
        runtime,
        "NCL-EXT::%PPRINT-LOGICAL-BLOCK",
        &[designator, object, &prefix, &per_line, &suffix, &function],
    )?
    .get())
}

/// `(return-from %pprint-block nil)`.
fn leave_block(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<HeapRootedWord> {
    let name = rooted_symbol(ctx, runtime, BLOCK_NAME)?;
    let nil = HeapRootedWord::new(ctx, Word::NIL)?;
    form(ctx, runtime, "RETURN-FROM", &[&name, &nil])
}

fn expand_pop(ctx: &mut ThreadContext, runtime: &Runtime) -> Result {
    let element = fresh_symbol(ctx, runtime)?;
    let element = HeapRootedWord::new(ctx, element)?;
    let pop = form(ctx, runtime, "NCL-EXT::%PPRINT-POP", &[])?;
    let binding = rooted_list(ctx, runtime, &[&element, &pop])?;
    let bindings = rooted_list(ctx, runtime, &[&binding])?;
    let marker = rooted_symbol(ctx, runtime, "NCL-EXT::%PPRINT-EXIT")?;
    let quoted = form(ctx, runtime, "QUOTE", &[&marker])?;
    let test = form(ctx, runtime, "EQ", &[&element, &quoted])?;
    let leave = leave_block(ctx, runtime)?;
    let choice = form(ctx, runtime, "IF", &[&test, &leave, &element])?;
    Ok(form(ctx, runtime, "LET", &[&bindings, &choice])?.get())
}

fn expand_exit(ctx: &mut ThreadContext, runtime: &Runtime) -> Result {
    let test = form(ctx, runtime, "NCL-EXT::%PPRINT-EXHAUSTED-P", &[])?;
    let leave = leave_block(ctx, runtime)?;
    let nil = HeapRootedWord::new(ctx, Word::NIL)?;
    Ok(form(ctx, runtime, "IF", &[&test, &leave, &nil])?.get())
}

/// The arguments of the macro form, rooted.
fn arguments(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<HeapRootedWords> {
    let mut values = elements(ctx, args.required(0)?)?;
    if values.is_empty() {
        return Err(ObjectError::TypeError);
    }
    values.remove(0);
    HeapRootedWords::new(ctx, &values)
}

pub fn expand_logical_block_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    let parts = arguments(ctx, args)?;
    expand_logical_block(ctx, runtime, &parts)
}

pub fn expand_pop_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    if !arguments(ctx, args)?.as_slice().is_empty() {
        return Err(ObjectError::TypeError);
    }
    expand_pop(ctx, runtime)
}

pub fn expand_exit_adapter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result {
    if !arguments(ctx, args)?.as_slice().is_empty() {
        return Err(ObjectError::TypeError);
    }
    expand_exit(ctx, runtime)
}
