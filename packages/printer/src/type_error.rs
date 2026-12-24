//! Type errors that name the rejected object and the expected type.

use ncl_object::typed::{ConditionErrorData, LispError, ObjectType};
use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_cons};

use crate::builtins::intern;

/// Record that `datum` is not a string.
pub const fn string_type_error(ctx: &mut ThreadContext, datum: Word) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError {
        datum,
        expected: ObjectType::String,
    });
    ObjectError::TypeError
}

/// Record that `datum` is not one of the keywords `names`.
///
/// # Errors
///
/// Returns an [`ObjectError`] when the type specifier cannot be allocated.
pub fn member_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    names: &[&str],
) -> Result<ObjectError, ObjectError> {
    let keywords = names.iter().map(|name| ("KEYWORD", *name));
    let specifier = std::iter::once(("COMMON-LISP", "MEMBER")).chain(keywords);
    specifier_type_error(ctx, runtime, datum, &specifier.collect::<Vec<_>>())
}

/// Record that `datum` is not of the type `(name ...)`, whose elements are
/// `(package, name)` symbols.
///
/// # Errors
///
/// Returns an [`ObjectError`] when the type specifier cannot be allocated.
pub fn specifier_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    specifier: &[(&str, &str)],
) -> Result<ObjectError, ObjectError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    for (package, name) in specifier.iter().rev() {
        let symbol = intern(ctx, runtime, package, name)?;
        list.set(make_cons(ctx, runtime, symbol, list.get())?);
    }
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type: list.get(),
    }));
    Ok(ObjectError::TypeError)
}
