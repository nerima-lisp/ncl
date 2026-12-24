//! Feature-expression evaluation for `#+` and `#-`.

use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word,
    classify_object, symbol_value,
};

use crate::dispatch::symbol_text;
use crate::error::ReadError;
use crate::reader::proper_list;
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
    eval_feature_expr(ctx, form.get(), &features, &mut Vec::new())
}

/// The features `#+` and `#-` test: the current value of `*features*`, or the
/// object runtime's registry when no `*features*` variable is bound.
fn current_features(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<HeapRootedWords, ReadError> {
    let value = runtime
        .find_package(ctx, "COMMON-LISP")
        // check-added-lines: allow(unbound) a runtime without the package has no variable
        .map_or(Ok(Word::UNBOUND), |common_lisp| {
            Package::from_word(common_lisp)
                .intern(ctx, runtime, "*FEATURES*")
                .and_then(|(symbol, _)| symbol_value(ctx, symbol))
        })?;
    // check-added-lines: allow(unbound) a runtime without the variable uses its registry
    if value == Word::UNBOUND {
        let mut features = HeapRootedWords::default();
        for name in runtime.features() {
            let feature = intern_in(ctx, runtime, "KEYWORD", &name.to_ascii_uppercase())?;
            features.push(ctx, feature)?;
        }
        return Ok(features);
    }
    let features = proper_list(ctx, value)?.ok_or(ObjectError::TypeError)?;
    Ok(HeapRootedWords::new(ctx, &features)?)
}

/// Evaluate `form`, which is inside the combinations `enclosing`. One of those
/// occurring in itself has no value.
fn eval_feature_expr(
    ctx: &ThreadContext,
    form: Word,
    features: &[Word],
    enclosing: &mut Vec<Word>,
) -> Result<bool, ReadError> {
    if matches!(classify_object(ctx, form), ObjectRef::Symbol(_)) {
        return Ok(features.contains(&form));
    }
    if enclosing.contains(&form) {
        return Err(ReadError::InvalidFeatureExpression);
    }
    let elements = proper_list(ctx, form)?.ok_or(ReadError::InvalidFeatureExpression)?;
    let (operator, arguments) = elements
        .split_first()
        .ok_or(ReadError::InvalidFeatureExpression)?;
    let operator = symbol_text(ctx, *operator).map_err(|_| ReadError::InvalidFeatureExpression)?;
    enclosing.push(form);
    let present = match (operator.as_str(), arguments) {
        ("AND", _) => eval_until(ctx, arguments, features, enclosing, false),
        ("OR", _) => eval_until(ctx, arguments, features, enclosing, true),
        ("NOT", [argument]) => {
            eval_feature_expr(ctx, *argument, features, enclosing).map(|present| !present)
        }
        // check-added-lines: allow(wildcard) any other operator is malformed
        _ => Err(ReadError::InvalidFeatureExpression),
    }?;
    enclosing.pop();
    Ok(present)
}

/// Evaluate `arguments` until one is `decisive`, which is then the result.
fn eval_until(
    ctx: &ThreadContext,
    arguments: &[Word],
    features: &[Word],
    enclosing: &mut Vec<Word>,
    decisive: bool,
) -> Result<bool, ReadError> {
    for argument in arguments {
        if eval_feature_expr(ctx, *argument, features, enclosing)? == decisive {
            return Ok(decisive);
        }
    }
    Ok(!decisive)
}
