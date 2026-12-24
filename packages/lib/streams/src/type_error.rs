//! Type errors that name the offending argument and the type it should have had.

use crate::character::common_lisp_symbol;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    LispError, ObjectError, ObjectType, Runtime, ThreadContext, Word, make_cons, with_root,
};

/// One element of a list-shaped type specifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
    Symbol(&'static str),
    Bound(usize),
}

/// Record that `datum` is not of a type the object layer names.
pub const fn type_error(ctx: &mut ThreadContext, datum: Word, expected: ObjectType) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    ObjectError::TypeError
}

/// Record that `datum` is not of `expected_type`, a Common Lisp type specifier.
pub const fn specified_type_error(
    ctx: &mut ThreadContext,
    datum: Word,
    expected_type: Word,
) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum,
        expected_type,
    }));
    ObjectError::TypeError
}

/// Record a type error whose specifier `build` allocates.
fn built_type_error(
    ctx: &mut ThreadContext,
    datum: Word,
    build: impl FnOnce(&mut ThreadContext) -> Result<Word, ObjectError>,
) -> ObjectError {
    let mut datum = datum;
    let expected_type = with_root(ctx, &mut datum, |ctx, _| build(ctx));
    expected_type.map_or_else(
        |error| error,
        |expected_type| specified_type_error(ctx, datum, expected_type),
    )
}

fn type_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    parts: &[Part],
) -> Result<Word, ObjectError> {
    parts.iter().rev().try_fold(Word::NIL, |mut list, part| {
        with_root(ctx, &mut list, |ctx, list| {
            let element = match part {
                Part::Symbol(name) => common_lisp_symbol(ctx, runtime, name)?,
                Part::Bound(bound) => {
                    Word::fixnum(i64::try_from(*bound).map_err(|_| ObjectError::Layout)?)
                }
            };
            make_cons(ctx, runtime, element, *list)
        })
    })
}

/// Record that `datum` is not of the type the Common Lisp symbol `name` names.
pub fn named_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    name: &str,
) -> ObjectError {
    built_type_error(ctx, datum, |ctx| common_lisp_symbol(ctx, runtime, name))
}

/// Record that the stream `datum` does not satisfy `predicate`.
pub fn direction_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    predicate: &'static str,
) -> ObjectError {
    let parts = [Part::Symbol("SATISFIES"), Part::Symbol(predicate)];
    built_type_error(ctx, datum, |ctx| type_list(ctx, runtime, &parts))
}

/// Record that `datum` is not an integer between zero and `limit`.
pub fn index_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    limit: usize,
) -> ObjectError {
    let parts = [Part::Symbol("INTEGER"), Part::Bound(0), Part::Bound(limit)];
    built_type_error(ctx, datum, |ctx| type_list(ctx, runtime, &parts))
}
