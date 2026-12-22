use std::path::Path;

use ncl_object::{
    BuiltinArgs, LispError, Local, MultipleValues, ObjectError, ObjectRef, ObjectType,
    ProgramError, Runtime, Scope, ThreadContext, Word, classify_object, slot_ref,
};

use crate::logical::{
    is_logical_pathname, logical_host_registered, logical_pathname_from_namestring,
    valid_logical_namestring,
};
use crate::pathname::{
    current_default_word, keyword_name, path_from_word, pathname_from_path, pathnamep_builtin,
    string_to_rust,
};

fn index(word: Word) -> Result<usize, ObjectError> {
    word.as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(ObjectError::TypeError)
}

fn logical_host(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Option<String>, ObjectError> {
    if !is_logical_pathname(ctx, runtime, word)? {
        return Ok(None);
    }
    let namestring = slot_ref(ctx, ncl_object::Instance::from_word(word), 0)?;
    let text = string_to_rust(ctx, namestring)?;
    Ok(text.split_once(':').map(|(host, _)| host.to_owned()))
}

fn parse_error(ctx: &mut ThreadContext, runtime: &Runtime) -> ObjectError {
    match ncl_conditions::make_typed_condition(
        ctx,
        runtime,
        ncl_conditions::ConditionIdentifier::ParseError,
        &[],
    ) {
        Ok(condition) => {
            ctx.set_pending_condition(condition.as_word());
            ObjectError::TypeError
        }
        Err(ncl_conditions::ConditionError::Object(error)) => error,
        Err(_) => ObjectError::Layout,
    }
}

fn parse_options(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
) -> Result<(usize, Option<usize>, bool), ObjectError> {
    let mut start = 0;
    let mut end = None;
    let mut junk = false;
    let mut seen_start = false;
    let mut seen_end = false;
    let mut seen_junk = false;
    if args.len() > 3 && !(args.len() - 3).is_multiple_of(2) {
        ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::OddKeywordArguments));
        return Err(ObjectError::TypeError);
    }
    let mut allow_other_keys = false;
    let mut seen_allow = false;
    for offset in (3..args.len()).step_by(2) {
        if keyword_name(ctx, runtime, args.required(offset)?)?.as_deref()
            == Some("ALLOW-OTHER-KEYS")
            && !seen_allow
        {
            allow_other_keys = args.required(offset + 1)? != Word::NIL;
            seen_allow = true;
        }
    }
    for offset in (3..args.len()).step_by(2) {
        let key =
            keyword_name(ctx, runtime, args.required(offset)?)?.ok_or(ObjectError::TypeError)?;
        let value = args.required(offset + 1)?;
        if key == "START" {
            if !seen_start {
                start = index(value)?;
                seen_start = true;
            }
        } else if key == "END" {
            if !seen_end {
                end = if value == Word::NIL {
                    None
                } else {
                    Some(index(value)?)
                };
                seen_end = true;
            }
        } else if key == "JUNK-ALLOWED" {
            if !seen_junk {
                junk = value != Word::NIL;
                seen_junk = true;
            }
        } else if key != "ALLOW-OTHER-KEYS" && !allow_other_keys {
            ctx.set_pending_lisp_error(LispError::ProgramError(ProgramError::UnknownKeyword));
            return Err(ObjectError::TypeError);
        }
    }
    Ok((start, end, junk))
}

pub fn parse_namestring_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let options = parse_options(ctx, runtime, args)?;
    let mut scope = Scope::new(ctx);
    let thing = scope.root::<Word>(Local::from_word(args.required(0)?));
    let supplied_default = args
        .get(2)
        .map(|word| scope.root::<Word>(Local::from_word(word)));
    let host_word = args.get(1).unwrap_or(Word::NIL);
    let host = if host_word == Word::NIL {
        None
    } else {
        if !matches!(
            classify_object(scope.context(), host_word),
            ObjectRef::String(_)
        ) {
            return Err(ObjectError::TypeError);
        }
        let text = string_to_rust(scope.context(), host_word)?;
        if !logical_host_registered(scope.context_mut(), runtime, &text)? {
            return Err(ObjectError::TypeError);
        }
        Some(text.to_ascii_uppercase())
    };
    let defaults = if let Some(defaults) = supplied_default {
        defaults
    } else {
        let word = current_default_word(scope.context_mut(), runtime)?;
        scope.root::<Word>(Local::from_word(word))
    };
    let defaults_word = scope.get(defaults).as_word();
    let mut default_host = logical_host(scope.context_mut(), runtime, defaults_word)?;
    let defaults_word = scope.get(defaults).as_word();
    if default_host.is_none()
        && matches!(
            classify_object(scope.context(), defaults_word),
            ObjectRef::String(_)
        )
    {
        let text = string_to_rust(scope.context(), defaults_word)?;
        if let Some((host, _)) = text.split_once(':')
            && valid_logical_namestring(&text)
            && logical_host_registered(scope.context_mut(), runtime, host)?
        {
            default_host = Some(host.to_ascii_uppercase());
        }
    }
    if default_host.is_none() {
        let defaults_word = scope.get(defaults).as_word();
        path_from_word(scope.context_mut(), runtime, defaults_word)?;
    }
    let thing_word = scope.get(thing).as_word();
    if pathnamep_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&[thing_word]),
        &mut MultipleValues::new(),
    )? != Word::NIL
    {
        let thing_word = scope.get(thing).as_word();
        let thing_host = logical_host(scope.context_mut(), runtime, thing_word)?;
        if host.is_some() && host != thing_host {
            return Err(ObjectError::TypeError);
        }
        let result = scope.get(thing).as_word();
        values.set(&[
            result,
            Word::fixnum(i64::try_from(options.0).map_err(|_| ObjectError::Layout)?),
        ]);
        return Ok(result);
    }
    let thing_word = scope.get(thing).as_word();
    if !matches!(
        classify_object(scope.context(), thing_word),
        ObjectRef::String(_)
    ) {
        scope
            .context_mut()
            .set_pending_lisp_error(LispError::TypeError {
                datum: thing_word,
                expected: ObjectType::String,
            });
        return Err(ObjectError::TypeError);
    }
    let text = string_to_rust(scope.context(), thing_word)?;
    parse_string(
        scope.context_mut(),
        runtime,
        &text,
        (host, default_host),
        options,
        values,
    )
}

fn parse_string(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    text: &str,
    hosts: (Option<String>, Option<String>),
    options: (usize, Option<usize>, bool),
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let (host, default_host) = hosts;
    let (start, end, junk) = options;
    let mut scope = Scope::new(ctx);
    let chars: Vec<char> = text.chars().collect();
    let end = end.unwrap_or(chars.len());
    if start > end || end > chars.len() {
        return Err(ObjectError::TypeError);
    }
    let text: String = chars.iter().skip(start).take(end - start).collect();
    let explicit = text
        .split_once(':')
        .map(|(head, _)| head.to_ascii_uppercase());
    let explicit_logical = if let Some(ref h) = explicit {
        valid_logical_namestring(&text) && logical_host_registered(scope.context_mut(), runtime, h)?
    } else {
        false
    };
    if let (Some(host), Some(explicit)) = (&host, &explicit)
        && host != explicit
    {
        return Err(ObjectError::TypeError);
    }
    let inherited_host = default_host
        .filter(|host| explicit.is_none() && valid_logical_namestring(&format!("{host}:{text}")));
    let chosen_host = host.or_else(|| {
        if explicit_logical {
            explicit.clone()
        } else {
            inherited_host
        }
    });
    let logical_text = chosen_host.as_ref().map(|host| {
        if explicit.is_some() {
            text.clone()
        } else {
            format!("{host}:{text}")
        }
    });
    let position = end;
    let logical_text = if let Some(candidate) = logical_text {
        if valid_logical_namestring(&candidate) {
            Some(candidate)
        } else if junk {
            let prefix: Vec<char> = text.chars().collect();
            let found = (0..prefix.len()).rev().find_map(|length| {
                let part: String = prefix.iter().take(length).collect();
                let candidate = if explicit.is_some() {
                    part
                } else {
                    format!("{}:{part}", chosen_host.as_deref().unwrap_or(""))
                };
                valid_logical_namestring(&candidate).then_some((candidate, length))
            });
            let length = found.map_or(0, |(_, length)| length);
            let position = start + length;
            values.set(&[
                Word::NIL,
                Word::fixnum(i64::try_from(position).map_err(|_| ObjectError::Layout)?),
            ]);
            return Ok(Word::NIL);
        } else {
            return Err(parse_error(scope.context_mut(), runtime));
        }
    } else {
        None
    };
    let result = if let Some(text) = logical_text {
        let namestring = scope.make_string(runtime, &text.chars().collect::<Vec<_>>())?;
        let namestring_word = scope.get(namestring).as_word();
        let result =
            logical_pathname_from_namestring(scope.context_mut(), runtime, namestring_word)?;
        if text.ends_with(':') {
            ncl_object::slot_set(
                scope.context_mut(),
                ncl_object::Instance::from_word(result),
                1,
                Word::NIL,
            )?;
        }
        result
    } else {
        pathname_from_path(scope.context_mut(), runtime, Path::new(&text))?
    };
    values.set(&[
        result,
        Word::fixnum(i64::try_from(position).map_err(|_| ObjectError::Layout)?),
    ]);
    Ok(result)
}
