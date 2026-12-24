//! Condition signalling shared by the environment builtins.

use ncl_conditions::{ConditionIdentifier, ConditionSlotValue, make_typed_condition};
use ncl_object::{
    HeapRootedWord, ObjectError, ObjectRef, Package, Runtime as ObjectRuntime, ThreadContext, Word,
    classify_object, make_cons, with_rooted_slice,
};

/// One element of the expected-type specifier carried by a `TYPE-ERROR`.
#[derive(Clone, Copy)]
pub enum TypeAtom {
    Symbol(&'static str),
    Integer(i64),
    /// A nested list specifier.
    List(&'static [Self]),
    /// The offending object itself, as in `(eql datum)`.
    Datum,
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
    let datum = HeapRootedWord::new(ctx, datum)?;
    let expected = make_specifier(ctx, object, &datum, specifier)?;
    with_rooted_slice(ctx, &[datum.get(), expected], |ctx, roots| {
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

fn make_specifier(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    datum: &HeapRootedWord,
    specifier: &[TypeAtom],
) -> Result<Word, ObjectError> {
    with_rooted_slice(ctx, &[Word::NIL], |ctx, roots| {
        for atom in specifier.iter().rev() {
            let element = match atom {
                TypeAtom::Integer(value) => Word::fixnum(*value),
                TypeAtom::Symbol(name) => {
                    let common_lisp = object
                        .find_package(ctx, "COMMON-LISP")
                        .ok_or(ObjectError::Layout)?;
                    Package::from_word(common_lisp).intern(ctx, object, name)?.0
                }
                TypeAtom::List(inner) => make_specifier(ctx, object, datum, inner)?,
                TypeAtom::Datum => datum.get(),
            };
            let tail = *roots.first().ok_or(ObjectError::Layout)?;
            let list = make_cons(ctx, object, element, tail)?;
            *roots.first_mut().ok_or(ObjectError::Layout)? = list;
        }
        roots.first().copied().ok_or(ObjectError::Layout)
    })
}

/// Signal a `FILE-ERROR` about the file that `pathname` designates.
///
/// The returned error must be propagated so the pending condition is raised.
pub fn signal_file_error(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    pathname: &HeapRootedWord,
) -> ObjectError {
    match make_typed_condition(
        ctx,
        object,
        ConditionIdentifier::FileError,
        &[ConditionSlotValue::from_word(pathname.get())],
    ) {
        Ok(condition) => {
            ctx.set_pending_condition(condition.as_word());
            ObjectError::TypeError
        }
        Err(error) => crate::load::condition_error_to_object_error(error),
    }
}

/// Read a string designator, signalling `TYPE-ERROR` for anything else.
pub fn string_designator(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    word: Word,
) -> Result<String, ObjectError> {
    if let Some(text) = ncl_arrays::string_text(ctx, word)? {
        return Ok(text.into_iter().collect());
    }
    let string = match classify_object(ctx, word) {
        ObjectRef::Character(code) => {
            return char::from_u32(code)
                .map(String::from)
                .ok_or(ObjectError::Layout);
        }
        ObjectRef::Symbol(_) => ncl_object::symbol_name(ctx, word)?,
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
