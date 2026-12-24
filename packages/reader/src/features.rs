//! Feature-expression evaluation for `#+` and `#-`.

use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectRef, Package, Runtime, ThreadContext, Word, car, cdr,
    classify_object, symbol_value,
};

use crate::dispatch::symbol_text;
use crate::error::ReadError;
use crate::token::intern_in;

/// Whether the feature expression `form` holds for the current features.
///
/// A symbol holds when it is itself a feature; `(and ...)`, `(or ...)`, and
/// `(not ...)` combine sub-expressions (CLHS 24.1.2.1).
pub fn feature_present(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    form: Word,
) -> Result<bool, ReadError> {
    let form = HeapRootedWord::new(ctx, form)?;
    let features = current_features(ctx, runtime)?;
    let features = features.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    eval_feature_expr(ctx, form.get(), &features)
}

/// The features `#+` and `#-` test: the current value of `*features*`, or the
/// object runtime's registry when no `*features*` variable is bound.
fn current_features(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<HeapRootedWords, ReadError> {
    let mut cursor = runtime
        .find_package(ctx, "COMMON-LISP")
        // check-added-lines: allow(unbound) a runtime without the package has no variable
        .map_or(Ok(Word::UNBOUND), |common_lisp| {
            Package::from_word(common_lisp)
                .intern(ctx, runtime, "*FEATURES*")
                .and_then(|(symbol, _)| symbol_value(ctx, symbol))
        })?;
    let mut features = HeapRootedWords::default();
    // check-added-lines: allow(unbound) a runtime without the variable has no value to read
    if cursor == Word::UNBOUND {
        for name in runtime.features() {
            let feature = intern_in(ctx, runtime, "KEYWORD", &name.to_ascii_uppercase())?;
            features.push(ctx, feature)?;
        }
        return Ok(features);
    }
    while cursor != Word::NIL {
        features.push(ctx, car(ctx, cursor)?)?;
        cursor = cdr(ctx, cursor)?;
    }
    Ok(features)
}

fn eval_feature_expr(
    ctx: &ThreadContext,
    form: Word,
    features: &[Word],
) -> Result<bool, ReadError> {
    if matches!(classify_object(ctx, form), ObjectRef::Symbol(_)) {
        return Ok(features.contains(&form));
    }
    if !form.is_cons() {
        return Err(ReadError::InvalidFeatureExpression);
    }
    let operator =
        symbol_text(ctx, car(ctx, form)?).map_err(|_| ReadError::InvalidFeatureExpression)?;
    let args = cdr(ctx, form)?;
    match operator.as_str() {
        "AND" => eval_all(ctx, args, features, false),
        "OR" => eval_all(ctx, args, features, true),
        "NOT" => eval_feature_expr(ctx, car(ctx, args)?, features).map(|present| !present),
        _ => Err(ReadError::InvalidFeatureExpression),
    }
}

/// Fold `and`/`or` over a feature-expression list.
fn eval_all(
    ctx: &ThreadContext,
    args: Word,
    features: &[Word],
    or: bool,
) -> Result<bool, ReadError> {
    let mut cursor = args;
    while cursor != Word::NIL {
        if eval_feature_expr(ctx, car(ctx, cursor)?, features)? == or {
            return Ok(or);
        }
        cursor = cdr(ctx, cursor)?;
    }
    Ok(!or)
}
