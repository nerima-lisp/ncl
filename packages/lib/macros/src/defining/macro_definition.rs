//! Building a macro function's `(lambda (whole environment) ...)` body
//! (CLHS 3.4.4).

use ncl_object::{ObjectError, Runtime, ThreadContext, Word, car, cdr};

use super::{progn_with_definition, quote};
use crate::destructuring::{
    expand_destructuring_bind, held_call, held_fresh, held_get, held_push, held_raw_list,
};
use crate::form::{list, symbol};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// Wrap an already-built `(lambda ...)` form as `(setf (accessor 'name)
/// (function lambda))`, shared by ordinary functions and macro functions
/// (whose lambda lists are built differently; see
/// [`macro_function_definition`]).
pub(super) fn finish_function_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    accessor: &str,
    lambda: Word,
) -> Result {
    ncl_object::with_roots(ctx, &[name, lambda], |ctx, roots| {
        let mut function_symbol = symbol(ctx, runtime, "FUNCTION")?;
        ncl_object::with_root(ctx, &mut function_symbol, |ctx, function_symbol| {
            let mut function = list(
                ctx,
                runtime,
                &[
                    *function_symbol,
                    roots.get(1).ok_or(ObjectError::TypeError)?.get(),
                ],
            )?;
            ncl_object::with_root(ctx, &mut function, |ctx, function| {
                let mut accessor_symbol = symbol(ctx, runtime, accessor)?;
                ncl_object::with_root(ctx, &mut accessor_symbol, |ctx, accessor_symbol| {
                    let mut quoted_name = quote(
                        ctx,
                        runtime,
                        roots.first().ok_or(ObjectError::TypeError)?.get(),
                    )?;
                    ncl_object::with_root(ctx, &mut quoted_name, |ctx, quoted_name| {
                        let mut place = list(ctx, runtime, &[*accessor_symbol, *quoted_name])?;
                        ncl_object::with_root(ctx, &mut place, |ctx, place| {
                            let mut setf_symbol = symbol(ctx, runtime, "SETF")?;
                            ncl_object::with_root(ctx, &mut setf_symbol, |ctx, setf_symbol| {
                                let operation =
                                    list(ctx, runtime, &[*setf_symbol, *place, *function])?;
                                progn_with_definition(
                                    ctx,
                                    runtime,
                                    roots.first().ok_or(ObjectError::TypeError)?.get(),
                                    operation,
                                )
                            })
                        })
                    })
                })
            })
        })
    })
}

/// Split a leading `&whole var` off a macro lambda list, per CLHS 3.4.4.
///
/// Returns the `&whole` variable (if present) and the remaining pattern.
fn strip_leading_whole(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    lambda_list: Word,
) -> std::result::Result<(Option<Word>, Word), ObjectError> {
    if !lambda_list.is_cons() {
        return Ok((None, lambda_list));
    }
    let head = car(ctx, lambda_list)?;
    if head != symbol(ctx, runtime, "&WHOLE")? {
        return Ok((None, lambda_list));
    }
    let rest = cdr(ctx, lambda_list)?;
    if !rest.is_cons() {
        return Err(ObjectError::TypeError);
    }
    let whole_variable = car(ctx, rest)?;
    let pattern = cdr(ctx, rest)?;
    Ok((Some(whole_variable), pattern))
}

fn strip_environment(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    held: &mut Vec<Word>,
    pattern: usize,
) -> Result<(Option<Word>, Word)> {
    let (result, refreshed) = ncl_object::with_roots(ctx, held, |ctx, roots| {
        let marker = symbol(ctx, runtime, "&ENVIRONMENT")?;
        let mut current = roots.get(pattern).ok_or(ObjectError::TypeError)?.get();
        let mut pieces = Vec::new();
        let mut environment = None;
        while current.is_cons() {
            let item = car(ctx, current)?;
            current = cdr(ctx, current)?;
            if item == marker {
                if environment.is_some() || !current.is_cons() {
                    return Err(ObjectError::TypeError);
                }
                environment = Some(ncl_object::HeapRootedWord::new(ctx, car(ctx, current)?)?);
                current = cdr(ctx, current)?;
            } else {
                pieces.push(ncl_object::HeapRootedWord::new(ctx, item)?);
            }
        }
        let tail = ncl_object::HeapRootedWord::new(ctx, current)?;
        for piece in pieces.iter().rev() {
            tail.set(ncl_object::make_cons(
                ctx,
                runtime,
                piece.get(),
                tail.get(),
            )?);
        }
        let result = (environment.map(|value| value.get()), tail.get());
        Ok((result, roots.iter().map(|root| **root).collect()))
    })?;
    *held = refreshed;
    Ok(result)
}

/// Build a macro function's `(lambda (whole environment) body...)`, where
/// `body` first
/// destructures `(cdr whole)` against `lambda_list` (see
/// [`crate::destructuring`]) and, if the pattern led with `&whole var`,
/// binds `var` to the entire call form (operator included) rather than just
/// the arguments, matching CLHS 3.4.4.
///
/// Calling the compiled function with the whole call form and the environment
/// object (see `ncl-runtime`'s `RuntimeMacroCaller::call_macro`) replaces
/// the previous convention of spreading each argument across registers,
/// which also fixes a reported non-deterministic crash: the register/rest
/// marshalling path in `call_macro_function` did not keep arguments beyond
/// the fourth rooted consistently, which `&rest`/`&body` macros with wide
/// argument lists could trip under GC pressure.
///
/// Every `Word` this function receives is copied into `held` before any
/// allocation, and every later use re-reads it from `held` rather than
/// keeping the original binding, so a garbage collection triggered by one
/// of the intermediate `list`/`symbol` calls cannot leave a stale reference
/// (see the `held_*` helpers in [`crate::destructuring`]).
pub(super) fn macro_function_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    accessor: &str,
    lambda_list: Word,
    body: &[Word],
) -> Result {
    ncl_object::with_roots(ctx, &[name], |ctx, roots| {
        let name = roots.first().ok_or(ObjectError::TypeError)?;
        let lambda = macro_function_lambda_impl(
            ctx,
            runtime,
            name.get(),
            lambda_list,
            body,
            if accessor == "COMPILER-MACRO-FUNCTION" {
                MacroParameters::CompilerMacro
            } else {
                MacroParameters::FormAndEnvironment
            },
        )?;
        finish_function_definition(ctx, runtime, name.get(), accessor, lambda)
    })
}

/// Build the lambda used by a macro function without choosing its storage place.
pub(super) fn macro_function_lambda(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    lambda_list: Word,
    body: &[Word],
    parameters: MacroParameters,
) -> Result {
    macro_function_lambda_impl(ctx, runtime, name, lambda_list, body, parameters)
}

/// What a generated expander is called with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MacroParameters {
    /// The whole form, as a `deftype` expander is.
    Form,
    /// The whole form and the environment object.
    FormAndEnvironment,
    /// As above, for a compiler macro, which also sees `funcall` forms.
    CompilerMacro,
}

fn macro_function_lambda_impl(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    lambda_list: Word,
    body: &[Word],
    parameters: MacroParameters,
) -> Result {
    let compiler_macro = parameters == MacroParameters::CompilerMacro;
    let takes_environment = parameters != MacroParameters::Form;
    let mut held = vec![name, lambda_list];
    held.extend_from_slice(body);
    let body_start = 2;
    // Interned while the inputs are held, so `strip_leading_whole` cannot allocate.
    crate::destructuring::held_symbol(ctx, runtime, &mut held, "&WHOLE")?;
    let (whole_variable, pattern) = strip_leading_whole(ctx, runtime, held_get(&held, 1)?)?;
    let pattern_index = held_push(&mut held, pattern);
    let whole_variable_index = held_push(&mut held, whole_variable.unwrap_or(Word::NIL));
    let whole_form = held_fresh(ctx, runtime, &mut held)?;
    let (environment, pattern_index) = if takes_environment {
        let (environment, pattern) = strip_environment(ctx, runtime, &mut held, pattern_index)?;
        let pattern_index = held_push(&mut held, pattern);
        (
            environment.map(|value| held_push(&mut held, value)),
            pattern_index,
        )
    } else {
        (None, pattern_index)
    };
    let cdr_call = held_call(ctx, runtime, &mut held, "CDR", &[whole_form])?;
    let value_index = if compiler_macro {
        let car = held_call(ctx, runtime, &mut held, "CAR", &[whole_form])?;
        let funcall = crate::destructuring::held_symbol(ctx, runtime, &mut held, "FUNCALL")?;
        let quoted = held_call(ctx, runtime, &mut held, "QUOTE", &[funcall])?;
        let is_funcall = held_call(ctx, runtime, &mut held, "EQ", &[car, quoted])?;
        let cddr = held_call(ctx, runtime, &mut held, "CDDR", &[whole_form])?;
        held_call(ctx, runtime, &mut held, "IF", &[is_funcall, cddr, cdr_call])?
    } else {
        cdr_call
    };
    let value_form = held_get(&held, value_index)?;
    let pattern_word = held_get(&held, pattern_index)?;
    let body_words = (body_start..body_start + body.len())
        .map(|index| held_get(&held, index))
        .collect::<std::result::Result<Vec<_>, ObjectError>>()?;
    let (destructured, refreshed) = ncl_object::with_roots(ctx, &held, |ctx, roots| {
        let destructured =
            expand_destructuring_bind(ctx, runtime, pattern_word, value_form, &body_words)?;
        Ok((destructured, roots.iter().map(|root| **root).collect()))
    })?;
    held = refreshed;
    let destructured_index = held_push(&mut held, destructured);
    let inner_body = if whole_variable.is_some() {
        let binding = held_raw_list(ctx, runtime, &mut held, &[whole_variable_index, whole_form])?;
        let bindings = held_raw_list(ctx, runtime, &mut held, &[binding])?;
        held_call(
            ctx,
            runtime,
            &mut held,
            "LET",
            &[bindings, destructured_index],
        )?
    } else {
        destructured_index
    };
    let params = if takes_environment {
        let environment = match environment {
            Some(index) => index,
            None => held_fresh(ctx, runtime, &mut held)?,
        };
        held_raw_list(ctx, runtime, &mut held, &[whole_form, environment])?
    } else {
        held_raw_list(ctx, runtime, &mut held, &[whole_form])?
    };
    let lambda = held_call(ctx, runtime, &mut held, "LAMBDA", &[params, inner_body])?;
    held_get(&held, lambda)
}

#[cfg(test)]
#[path = "macro_definition_tests.rs"]
mod tests;
