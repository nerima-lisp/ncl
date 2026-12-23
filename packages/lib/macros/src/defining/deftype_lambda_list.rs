use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectError, ObjectRef, RootSlot, Runtime, ThreadContext,
    Word, classify_object,
};

use crate::form::{list, symbol};

use super::{form_elements, quote};

pub(super) fn deftype_lambda_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    lambda_list: Word,
) -> Result<Word, ObjectError> {
    let (parts, tail) = lambda_list_parts(ctx, lambda_list)?;
    ncl_object::with_roots(ctx, &parts, |ctx, roots| {
        let tail = ncl_object::HeapRootedWord::new(ctx, tail)?;
        let mut default_star = symbol(ctx, runtime, "*")?;
        ncl_object::with_root(ctx, &mut default_star, |ctx, default_star| {
            let default_form = quote(ctx, runtime, *default_star)?;
            ncl_object::with_root(ctx, &mut default_form.clone(), |ctx, default_form| {
                let mut section = None;
                // `&aux` init forms are ordinary forms, so no `'*` default applies to them.
                let mut aux = false;
                let mut values = HeapRootedWords::default();
                for part in roots {
                    let word = part.get();
                    let value = if aux {
                        word
                    } else if symbol_named(ctx, word, "&AUX")? {
                        aux = true;
                        word
                    } else if symbol_named(ctx, word, "&OPTIONAL")? {
                        section = Some(false);
                        word
                    } else if symbol_named(ctx, word, "&KEY")? {
                        section = Some(true);
                        word
                    } else if is_lambda_list_marker(ctx, word)? {
                        section = None;
                        word
                    } else if let Some(is_key) = section {
                        defaulted_parameter(ctx, runtime, word, default_form, is_key)?
                    } else if word.is_cons() {
                        deftype_lambda_list(ctx, runtime, word)?
                    } else {
                        word
                    };
                    values.push(ctx, value)?;
                }
                let values = values.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
                list_with_tail(ctx, runtime, &values, tail.get())
            })
        })
    })
}

fn lambda_list_parts(
    ctx: &ThreadContext,
    mut lambda_list: Word,
) -> Result<(Vec<Word>, Word), ObjectError> {
    let mut parts = Vec::new();
    while lambda_list.is_cons() {
        parts.push(ncl_object::car(ctx, lambda_list)?);
        lambda_list = ncl_object::cdr(ctx, lambda_list)?;
    }
    Ok((parts, lambda_list))
}

fn list_with_tail(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
    tail: Word,
) -> Result<Word, ObjectError> {
    ncl_object::with_roots(ctx, values, |ctx, values| {
        let mut result = tail;
        for value in values.iter().rev() {
            result = ncl_object::with_root(ctx, &mut result, |ctx, result| {
                ncl_object::make_cons(ctx, runtime, **value, *result)
            })?;
        }
        Ok(result)
    })
}

fn defaulted_parameter(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut parameter: Word,
    default: RootSlot<'_>,
    is_key: bool,
) -> Result<Word, ObjectError> {
    if !parameter.is_cons() {
        return list(ctx, runtime, &[parameter, default.get()]);
    }
    let has_default = form_elements(ctx, parameter)?.len() > 1;
    let mut name = ncl_object::car(ctx, parameter)?;
    let destructured = !is_key && name.is_cons();
    if has_default && !destructured {
        return Ok(parameter);
    }
    ncl_object::with_root(ctx, &mut parameter, |ctx, parameter| {
        if destructured {
            name = deftype_lambda_list(ctx, runtime, name)?;
        }
        if has_default {
            let rest = ncl_object::cdr(ctx, parameter.get())?;
            ncl_object::make_cons(ctx, runtime, name, rest)
        } else {
            list(ctx, runtime, &[name, default.get()])
        }
    })
}

fn is_lambda_list_marker(ctx: &ThreadContext, word: Word) -> Result<bool, ObjectError> {
    [
        "&REST",
        "&BODY",
        "&ALLOW-OTHER-KEYS",
        "&WHOLE",
        "&ENVIRONMENT",
        "&DESTRUCTURING",
    ]
    .iter()
    .try_fold(false, |found, name| {
        Ok(found || symbol_named(ctx, word, name)?)
    })
}

fn symbol_named(ctx: &ThreadContext, word: Word, name: &str) -> Result<bool, ObjectError> {
    if !matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(false);
    }
    let name_word = ncl_object::symbol_name(ctx, word)?;
    let expected = name.chars().collect::<Vec<_>>();
    let length = ncl_object::string_length(ctx, name_word)?;
    if length != expected.len() {
        return Ok(false);
    }
    for (index, character) in expected.iter().enumerate() {
        if ncl_object::string_ref(ctx, name_word, index)? != *character {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
#[path = "deftype_lambda_list_tests.rs"]
mod tests;
