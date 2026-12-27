use super::held::Emit;
use super::{ObjectError, Result, Runtime, ThreadContext, Word};
use ncl_object::LispError;

pub(super) fn type_declaration(
    emit: &mut Emit<'_>,
    type_spec: usize,
    variable: usize,
) -> Result<usize> {
    let declaration = emit.form("COMMON-LISP::TYPE", &[type_spec, variable])?;
    emit.form("COMMON-LISP::DECLARE", &[declaration])
}

fn loop_type_error(ctx: &mut ThreadContext, runtime: &Runtime, message: &str) -> ObjectError {
    let characters = message.chars().collect::<Vec<_>>();
    match ncl_object::make_string(ctx, runtime, &characters) {
        Ok(format_control) => {
            ctx.set_pending_lisp_error(LispError::SimpleError {
                format_control,
                format_arguments: Word::NIL,
            });
            ObjectError::TypeError
        }
        Err(error) => error,
    }
}

fn invalid_type_specifier(ctx: &mut ThreadContext, runtime: &Runtime) -> ObjectError {
    loop_type_error(ctx, runtime, "Invalid LOOP type specifier")
}

fn unsupported_type_default(ctx: &mut ThreadContext, runtime: &Runtime) -> ObjectError {
    loop_type_error(
        ctx,
        runtime,
        "Unsupported LOOP type default: no supported initial value satisfies the type specifier",
    )
}

/// What happens to a variable that is bound without an initial value.
#[derive(Clone, Copy)]
pub(super) enum Unset {
    /// The loop assigns the variable before the body runs.
    Assigned,
    /// The variable keeps the default value of its type.
    Kept,
}

/// The value a variable is bound to, and the type to declare for it.
pub(super) struct TypedValue {
    pub value: usize,
    pub type_spec: usize,
}

/// The binding of a variable that has no initial value yet.
///
/// When no known value has the declared type, a variable that is about to be
/// assigned is bound to `nil`, and its declaration admits that.
pub(super) fn typed_placeholder(
    emit: &mut Emit<'_>,
    type_spec: usize,
    unset: Unset,
) -> Result<TypedValue> {
    let candidates = [Word::NIL, Word::fixnum(0), Word::character(0)];
    match (value_of_type(emit, type_spec, &candidates)?, unset) {
        (Some(value), _) => Ok(TypedValue { value, type_spec }),
        (None, Unset::Kept) => Err(unsupported_type_default(emit.ctx, emit.runtime)),
        (None, Unset::Assigned) => {
            let value = emit.nil();
            widened(emit, type_spec, value)
        }
    }
}

/// The binding of a total, which starts at zero whatever its declared type is.
pub(super) fn typed_total(emit: &mut Emit<'_>, type_spec: usize) -> Result<TypedValue> {
    if let Some(value) = value_of_type(emit, type_spec, &[Word::fixnum(0)])? {
        return Ok(TypedValue { value, type_spec });
    }
    let value = emit.fixnum(0);
    widened(emit, type_spec, value)
}

pub(super) fn typed_numeric_placeholder(emit: &mut Emit<'_>, type_spec: usize) -> Result<usize> {
    value_of_type(emit, type_spec, &[Word::fixnum(0)])?
        .ok_or_else(|| unsupported_type_default(emit.ctx, emit.runtime))
}

/// Bind to `value` under the type `(or (eql value) type-spec)`.
fn widened(emit: &mut Emit<'_>, type_spec: usize, value: usize) -> Result<TypedValue> {
    let only = emit.form("EQL", &[value])?;
    let type_spec = emit.form("OR", &[only, type_spec])?;
    Ok(TypedValue { value, type_spec })
}

/// A candidate, or else a float zero or an empty string, of the given type.
fn value_of_type(
    emit: &mut Emit<'_>,
    type_spec: usize,
    candidates: &[Word],
) -> Result<Option<usize>> {
    let runtime = emit.runtime;
    let type_spec = expanded_type(emit, type_spec)?;
    for candidate in candidates.iter().copied() {
        if let Some(candidate) =
            typed_candidate_matches(emit.ctx, runtime, &mut emit.held, type_spec, candidate)?
        {
            return Ok(Some(emit.word(candidate)));
        }
    }

    for make in &[make_zero, make_empty_string] {
        let (value, refreshed) = ncl_object::with_roots(emit.ctx, &emit.held, |ctx, roots| {
            let value = make(ctx, runtime)?;
            let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
            Ok((value, refreshed))
        })?;
        emit.held = refreshed;
        let index = emit.word(value);
        let value = emit.get(index)?;
        if typed_candidate_matches(emit.ctx, runtime, &mut emit.held, type_spec, value)?.is_some() {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// The held index of the type specifier with its `deftype` names expanded.
fn expanded_type(emit: &mut Emit<'_>, type_spec: usize) -> Result<usize> {
    let mut invalid_type = false;
    let expanded = emit.allocating(|ctx, runtime, held| {
        let specifier = held.get(type_spec).copied().ok_or(ObjectError::TypeError)?;
        ncl_types::expand_deftype_specifier(ctx, runtime, specifier).map_err(|error| {
            if let ncl_types::TypeError::Object(error) = error
                && (ctx.is_unwinding() || !matches!(error, ObjectError::TypeError))
            {
                return error;
            }
            invalid_type = true;
            ObjectError::TypeError
        })
    });
    if invalid_type {
        return Err(invalid_type_specifier(emit.ctx, emit.runtime));
    }
    expanded
}

fn make_zero(ctx: &mut ThreadContext, runtime: &Runtime) -> Result {
    Ok(ncl_object::make_double(ctx, runtime, 0.0)?.as_word())
}

fn make_empty_string(ctx: &mut ThreadContext, runtime: &Runtime) -> Result {
    ncl_object::make_string(ctx, runtime, &[])
}

fn typed_candidate_matches(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    type_spec: usize,
    candidate: Word,
) -> Result<Option<Word>> {
    let candidate_index = held.len();
    held.push(candidate);
    let mut invalid_type = false;
    let check = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let check = (|| {
            let type_word = roots
                .get(type_spec)
                .map(|root| **root)
                .ok_or(ObjectError::TypeError)?;
            let specifier = ncl_types::parse_type_specifier(ctx, type_word).map_err(|error| {
                if let ncl_types::TypeError::Object(error @ ObjectError::Storage(_)) = error {
                    return error;
                }
                invalid_type = true;
                ObjectError::TypeError
            })?;
            let candidate = roots
                .get(candidate_index)
                .map(|root| **root)
                .ok_or(ObjectError::TypeError)?;
            ncl_types::typep(ctx, runtime, candidate, &specifier).map_err(ObjectError::from)
        })();
        let refreshed = roots.iter().map(|root| **root).collect::<Vec<_>>();
        Ok((check, refreshed))
    });
    let (check, refreshed) = match check {
        Ok(result) => result,
        Err(error) => {
            held.pop();
            return Err(error);
        }
    };
    *held = refreshed;
    let candidate = held.pop().ok_or(ObjectError::TypeError)?;
    match check {
        Ok(true) => Ok(Some(candidate)),
        Err(ObjectError::TypeError) if invalid_type => Err(invalid_type_specifier(ctx, runtime)),
        Err(ObjectError::UndefinedFunction) => Err(unsupported_type_default(ctx, runtime)),
        Ok(false) | Err(ObjectError::TypeError) => Ok(None),
        Err(error) => Err(error),
    }
}
