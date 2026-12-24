//! Validation of global Common Lisp function names.

use crate::{
    LispError, ObjectError, ObjectType, RootSlot, Runtime, ThreadContext, Word, car, cdr,
    symbol_name,
};

/// Return the base symbol and whether the name denotes a SETF function.
///
/// # Errors
/// Returns a type error when the name is not a symbol or `(setf symbol)`, and
/// records it as pending with the whole name as its datum.
pub fn function_name_base(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut name: Word,
) -> Result<(Word, bool), ObjectError> {
    crate::with_root(ctx, &mut name, |ctx, name| {
        let parsed = parse(ctx, runtime, name);
        if parsed == Err(ObjectError::TypeError) {
            ctx.set_pending_lisp_error(LispError::TypeError {
                datum: *name,
                expected: ObjectType::Symbol,
            });
        }
        parsed
    })
}

fn parse(
    ctx: &ThreadContext,
    runtime: &Runtime,
    name: RootSlot<'_>,
) -> Result<(Word, bool), ObjectError> {
    if !name.is_cons() {
        symbol_name(ctx, *name)?;
        return Ok((*name, false));
    }
    let operator = car(ctx, *name)?;
    let text = symbol_name(ctx, operator)?;
    let package = crate::symbol_package(ctx, operator)?;
    if runtime.find_package(ctx, "COMMON-LISP") != Some(package)
        || !crate::hash_table::string_equal(ctx, text, "SETF")
    {
        return Err(ObjectError::TypeError);
    }
    let rest = cdr(ctx, *name)?;
    if !rest.is_cons() || cdr(ctx, rest)? != Word::NIL {
        return Err(ObjectError::TypeError);
    }
    let base = car(ctx, rest)?;
    symbol_name(ctx, base)?;
    Ok((base, true))
}
