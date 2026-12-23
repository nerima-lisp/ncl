//! Feature-expression evaluation for `#+` and `#-`.

use ncl_object::{
    Package, Runtime, ThreadContext, Word, car, cdr, string_length, string_ref, symbol_name,
    symbol_value,
};

use crate::error::ReadError;

/// The feature names `#+` and `#-` test: the current value of `*features*`, or
/// the object runtime's registry when no `*features*` variable is bound.
pub fn current_features(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Vec<String>, ReadError> {
    let mut cursor = runtime
        .find_package(ctx, "COMMON-LISP")
        // check-added-lines: allow(unbound) a runtime without the package has no variable
        .map_or(Ok(Word::UNBOUND), |common_lisp| {
            Package::from_word(common_lisp)
                .intern(ctx, runtime, "*FEATURES*")
                .and_then(|(symbol, _)| symbol_value(ctx, symbol))
        })?;
    // check-added-lines: allow(unbound) a runtime without the variable has no value to read
    if cursor == Word::UNBOUND {
        return Ok(runtime.features());
    }
    let mut names = Vec::new();
    while cursor != Word::NIL {
        if let Some(name) = symbol_name_string(ctx, car(ctx, cursor)?)? {
            names.push(name);
        }
        cursor = cdr(ctx, cursor)?;
    }
    Ok(names)
}

/// Evaluate a read feature expression against a list of feature names.
///
/// A symbol is present when its name matches a feature; `(and ...)`,
/// `(or ...)`, and `(not ...)` combine sub-expressions per CLHS 24.1.2.1.
pub fn eval_feature_expr(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Word,
    features: &[String],
) -> Result<bool, ReadError> {
    if let Some(name) = symbol_name_string(ctx, form)? {
        return Ok(features
            .iter()
            .any(|feature| feature.eq_ignore_ascii_case(&name)));
    }
    if !form.is_cons() {
        return Err(ReadError::InvalidFeatureExpression);
    }
    let head = car(ctx, form)?;
    let Some(head_name) = symbol_name_string(ctx, head)? else {
        return Err(ReadError::InvalidFeatureExpression);
    };
    let args = cdr(ctx, form)?;
    match head_name.as_str() {
        "AND" => eval_all(ctx, runtime, args, features, false),
        "OR" => eval_all(ctx, runtime, args, features, true),
        "NOT" => {
            let operand = car(ctx, args)?;
            eval_feature_expr(ctx, runtime, operand, features).map(|present| !present)
        }
        _ => Err(ReadError::InvalidFeatureExpression),
    }
}

/// Fold `and`/`or` over a feature-expression list.
fn eval_all(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: Word,
    features: &[String],
    or: bool,
) -> Result<bool, ReadError> {
    let mut cursor = args;
    while cursor != Word::NIL {
        let item = car(ctx, cursor)?;
        let present = eval_feature_expr(ctx, runtime, item, features)?;
        if or == present {
            return Ok(or);
        }
        cursor = cdr(ctx, cursor)?;
    }
    Ok(!or)
}

/// The name of a symbol as a Rust string, or `None` when `word` is not a symbol.
fn symbol_name_string(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ReadError> {
    let Ok(name) = symbol_name(ctx, word) else {
        return Ok(None);
    };
    let length = string_length(ctx, name)?;
    let mut result = String::with_capacity(length);
    for index in 0..length {
        result.push(string_ref(ctx, name, index)?);
    }
    Ok(Some(result))
}
