//! Condition signalling shared by the environment builtins.

use ncl_conditions::{ConditionIdentifier, ConditionSlotValue, make_typed_condition};
use ncl_object::{
    ObjectError, ObjectRef, Package, Runtime as ObjectRuntime, ThreadContext, Word,
    classify_object, make_cons, with_rooted_slice,
};

/// One element of the expected-type specifier carried by a `TYPE-ERROR`.
#[derive(Clone, Copy)]
pub enum TypeAtom {
    Symbol(&'static str),
    Integer(i64),
}

/// Signal a `TYPE-ERROR` whose expected type is the list `specifier`.
///
/// The returned error must be propagated so the pending condition is raised.
pub fn type_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    datum: Word,
    specifier: &[TypeAtom],
) -> ObjectError {
    match make_type_error(ctx, object, datum, specifier) {
        Ok(condition) => {
            ctx.set_pending_condition(condition);
            ObjectError::TypeError
        }
        Err(error) => error,
    }
}

fn make_type_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    datum: Word,
    specifier: &[TypeAtom],
) -> Result<Word, ObjectError> {
    with_rooted_slice(ctx, &[datum, Word::NIL], |ctx, roots| {
        for atom in specifier.iter().rev() {
            let element = match atom {
                TypeAtom::Integer(value) => Word::fixnum(*value),
                TypeAtom::Symbol(name) => {
                    let common_lisp = object
                        .find_package(ctx, "COMMON-LISP")
                        .ok_or(ObjectError::Layout)?;
                    Package::from_word(common_lisp).intern(ctx, object, name)?.0
                }
            };
            let tail = *roots.get(1).ok_or(ObjectError::Layout)?;
            let list = make_cons(ctx, object, element, tail)?;
            *roots.get_mut(1).ok_or(ObjectError::Layout)? = list;
        }
        let [datum, expected] = roots else {
            return Err(ObjectError::Layout);
        };
        make_typed_condition(
            ctx,
            object,
            ConditionIdentifier::TypeError,
            &[
                ConditionSlotValue::from_word(*datum),
                ConditionSlotValue::from_word(*expected),
            ],
        )
        .map(ncl_conditions::ConditionRecord::as_word)
        .map_err(|_| ObjectError::Layout)
    })
}

/// Read a string designator, signalling `TYPE-ERROR` for anything else.
pub fn string_designator(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    word: Word,
) -> Result<String, ObjectError> {
    let string = match classify_object(ctx, word) {
        ObjectRef::Character(code) => {
            return char::from_u32(code)
                .map(String::from)
                .ok_or(ObjectError::Layout);
        }
        ObjectRef::Symbol(_) => ncl_object::symbol_name(ctx, word)?,
        ObjectRef::String(_) => word,
        ObjectRef::Cons(_) if word == Word::NIL => ncl_object::symbol_name(ctx, word)?,
        _other => {
            return Err(type_error(
                ctx,
                object,
                word,
                &[
                    TypeAtom::Symbol("OR"),
                    TypeAtom::Symbol("STRING"),
                    TypeAtom::Symbol("SYMBOL"),
                    TypeAtom::Symbol("CHARACTER"),
                ],
            ));
        }
    };
    ncl_compiler_front::form::word_string(ctx, string).map_err(|_| ObjectError::TypeError)
}
