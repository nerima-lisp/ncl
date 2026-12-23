//! Expansion of the short and long forms of DEFSETF.
//!
//! Both forms store a list under the definition property of the access
//! function: `(updater [documentation])` for the short form, and
//! `(function documentation store-count)` for the long form. The function of
//! the long form takes one list, the store variables followed by the place's
//! temporary variables, and returns the storing form.

use super::{
    DEFINITION_PROPERTY, ensure_form_operator, ensure_symbol, form_elements, lambda_body_prefix,
    list, property_definition, quote, required, symbol,
};
use crate::destructuring::expand_destructuring_bind;
use crate::form::fresh_symbol;
use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object,
};

const UNSUPPORTED_KEYWORDS: [&str; 7] = [
    "&KEY",
    "&ALLOW-OTHER-KEYS",
    "&AUX",
    "&BODY",
    "&ENVIRONMENT",
    "&WHOLE",
    "&MACRO",
];
const PLACE_ONLY_KEYWORDS: [&str; 2] = ["&OPTIONAL", "&REST"];
const UNSUPPORTED_DECLARATIONS: [&str; 4] = ["SPECIAL", "TYPE", "FTYPE", "DYNAMIC-EXTENT"];

pub(super) fn defsetf(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let parts = form_elements(ctx, required(args, 0)?)?;
    let parts = HeapRootedWords::new(ctx, &parts)?;
    ensure_form_operator(ctx, runtime, &words(parts.as_slice()), "DEFSETF")?;
    let [_, name, definition @ ..] = parts.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    ensure_symbol(ctx, name.get())?;
    let value = match definition {
        [updater, ..] if is_name(ctx, updater.get()) => {
            let definition = list(ctx, runtime, &words(definition))?;
            quote(ctx, runtime, definition)?
        }
        [lambda_list, stores, body @ ..] => {
            long_definition(ctx, runtime, name, lambda_list, stores, body)?
        }
        [] | [_] => return Err(ObjectError::TypeError),
    };
    property_definition(ctx, runtime, name.get(), DEFINITION_PROPERTY, value)
}

fn words(roots: &[HeapRootedWord]) -> Vec<Word> {
    roots.iter().map(HeapRootedWord::get).collect()
}

fn is_name(ctx: &ThreadContext, word: Word) -> bool {
    word != Word::NIL && matches!(classify_object(ctx, word), ObjectRef::Symbol(_))
}

/// Reject every parameter that is not a variable name. Only an `&OPTIONAL`
/// parameter may be a list, `(variable [default [supplied-p]])`.
fn ensure_parameters(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    parameters: &[HeapRootedWord],
) -> Result<(), ObjectError> {
    let optional = symbol(ctx, runtime, "&OPTIONAL")?;
    let optional = HeapRootedWord::new(ctx, optional)?;
    let rest = symbol(ctx, runtime, "&REST")?;
    let rest = HeapRootedWord::new(ctx, rest)?;
    let mut accepts_default = false;
    for parameter in parameters {
        let parameter = parameter.get();
        if parameter == optional.get() || parameter == rest.get() {
            accepts_default = parameter == optional.get();
            continue;
        }
        let valid = if accepts_default && parameter.is_cons() {
            match form_elements(ctx, parameter)?.as_slice() {
                [name] | [name, _] => is_name(ctx, *name),
                [name, _, supplied] => is_name(ctx, *name) && is_name(ctx, *supplied),
                [] | [_, _, _, _, ..] => false,
            }
        } else {
            is_name(ctx, parameter)
        };
        if !valid {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(())
}

fn reject_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    words: &[HeapRootedWord],
    rejected: &[&str],
) -> Result<(), ObjectError> {
    for name in rejected {
        let rejected = symbol(ctx, runtime, name)?;
        if words.iter().any(|word| word.get() == rejected) {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(())
}

/// Reject the declarations that DEFSETF cannot honor on its variables.
fn reject_unsupported_declarations(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    declarations: &[&HeapRootedWord],
) -> Result<(), ObjectError> {
    let mut identifiers = HeapRootedWords::default();
    for declaration in declarations {
        for specifier in form_elements(ctx, declaration.get())?.into_iter().skip(1) {
            if specifier.is_cons() {
                identifiers.push(ctx, ncl_object::car(ctx, specifier)?)?;
            }
        }
    }
    reject_symbols(
        ctx,
        runtime,
        identifiers.as_slice(),
        &UNSUPPORTED_DECLARATIONS,
    )
}

/// Build `(list (function (lambda (variables) ...)) documentation store-count)`.
fn long_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &HeapRootedWord,
    lambda_list: &HeapRootedWord,
    stores: &HeapRootedWord,
    body: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let parameters = form_elements(ctx, lambda_list.get())?;
    let parameters = HeapRootedWords::new(ctx, &parameters)?;
    let stores = form_elements(ctx, stores.get())?;
    let stores = HeapRootedWords::new(ctx, &stores)?;
    reject_symbols(ctx, runtime, parameters.as_slice(), &UNSUPPORTED_KEYWORDS)?;
    reject_symbols(ctx, runtime, stores.as_slice(), &UNSUPPORTED_KEYWORDS)?;
    reject_symbols(ctx, runtime, stores.as_slice(), &PLACE_ONLY_KEYWORDS)?;
    ensure_parameters(ctx, runtime, parameters.as_slice())?;
    ensure_parameters(ctx, runtime, stores.as_slice())?;
    let store_count = i64::try_from(stores.as_slice().len()).map_err(|_| ObjectError::TypeError)?;

    let mut pattern = words(stores.as_slice());
    pattern.extend(words(parameters.as_slice()));
    let pattern = list(ctx, runtime, &pattern)?;
    let pattern = HeapRootedWord::new(ctx, pattern)?;
    let prefix = lambda_body_prefix(ctx, runtime, body)?;
    let (prefix_forms, forms) = body.split_at(prefix.len());
    let declarations = prefix_forms
        .iter()
        .filter(|form| form.get().is_cons())
        .collect::<Vec<_>>();
    reject_unsupported_declarations(ctx, runtime, &declarations)?;
    let documentation = prefix.docstring_index().and_then(|index| body.get(index));
    let function = body_function(ctx, runtime, name, &pattern, &declarations, forms)?;
    let function = HeapRootedWord::new(ctx, function)?;
    let operator = symbol(ctx, runtime, "LIST")?;
    list(
        ctx,
        runtime,
        &[
            operator,
            function.get(),
            documentation.map_or(Word::NIL, HeapRootedWord::get),
            Word::fixnum(store_count),
        ],
    )
}

/// Build `(function (lambda (variables) ...))`, whose body destructures
/// `variables` against `pattern` around `(block name form...)`.
fn body_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &HeapRootedWord,
    pattern: &HeapRootedWord,
    declarations: &[&HeapRootedWord],
    forms: &[HeapRootedWord],
) -> Result<Word, ObjectError> {
    let mut block = vec![symbol(ctx, runtime, "BLOCK")?, name.get()];
    block.extend(words(forms));
    let block = list(ctx, runtime, &block)?;
    let block = HeapRootedWord::new(ctx, block)?;
    let variables = fresh_symbol(ctx, runtime)?;
    let variables = HeapRootedWord::new(ctx, variables)?;
    let mut body = declarations
        .iter()
        .map(|declaration| declaration.get())
        .collect::<Vec<_>>();
    body.push(block.get());
    let body = expand_destructuring_bind(ctx, runtime, pattern.get(), variables.get(), &body)?;
    let body = HeapRootedWord::new(ctx, body)?;
    let parameters = list(ctx, runtime, &[variables.get()])?;
    let parameters = HeapRootedWord::new(ctx, parameters)?;
    let lambda = symbol(ctx, runtime, "LAMBDA")?;
    let lambda = list(ctx, runtime, &[lambda, parameters.get(), body.get()])?;
    let lambda = HeapRootedWord::new(ctx, lambda)?;
    let function = symbol(ctx, runtime, "FUNCTION")?;
    list(ctx, runtime, &[function, lambda.get()])
}

#[cfg(test)]
#[path = "defsetf_tests.rs"]
mod tests;
