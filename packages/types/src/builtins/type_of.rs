//! `TYPE-OF` answers that depend on more than the kind of the object.

use ncl_arrays::{is_string, vector_length};
use ncl_object::{
    Bignum, Handle, Local, ObjectError, ObjectRef, Runtime, Scope, ThreadContext, Word,
    array_dimensions, bignum_sign, classify_object, simple_vector_length, simple_vector_ref,
    string_ref, structure_layout,
};

use super::coercion::call_common_lisp;
use super::intern_common_lisp;
use crate::typep::{array_element, is_standard_char};
use crate::typeset::Element;

const COMMON_LISP: &str = "COMMON-LISP";
const MOST_POSITIVE_FIXNUM: i64 = i64::MAX >> 1;

/// CLHS TYPE-OF 1.a: the answer is a recognizable subtype of every built-in
/// type that has the object as an element. `None` means that the kind of the
/// object decides alone.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "The remaining kinds are arrays or need no closer look."
)]
pub(super) fn narrow_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    match classify_object(ctx, object) {
        ObjectRef::Fixnum(0 | 1) => intern_common_lisp(ctx, runtime, "BIT").map(Some),
        ObjectRef::Fixnum(value) if value > 0 => fixnum_range(ctx, runtime).map(Some),
        ObjectRef::Bignum(word) if !bignum_sign(ctx, Bignum::from_word(word))? => {
            above_fixnums(ctx, runtime).map(Some)
        }
        ObjectRef::Character(code) if is_standard_char(code) => {
            intern_common_lisp(ctx, runtime, "STANDARD-CHAR").map(Some)
        }
        ObjectRef::Structure(_) => structure_type(ctx, runtime, object),
        ObjectRef::Function(_) | ObjectRef::Closure(_) | ObjectRef::Stream(_) => {
            standard_class_type(ctx, runtime, object)
        }
        _ => array_type(ctx, runtime, object), // check-added-lines: allow(wildcard) `array_type` tells arrays from the rest
    }
}

fn list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    items: &[Handle<'ctx>],
) -> Result<Handle<'ctx>, ObjectError> {
    let nil = scope.root(Local::from_word(Word::NIL));
    items
        .iter()
        .rev()
        .try_fold(nil, |rest, item| scope.make_cons(runtime, *item, rest))
}

/// `(integer 0 most-positive-fixnum)`.
fn fixnum_range(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let integer = scope.intern(runtime, COMMON_LISP, "INTEGER")?;
    let low = scope.root(Local::from_word(Word::fixnum(0)));
    let high = scope.root(Local::from_word(Word::fixnum(MOST_POSITIVE_FIXNUM)));
    let range = list(&mut scope, runtime, &[integer, low, high])?;
    Ok(scope.get(range).as_word())
}

/// `(integer (most-positive-fixnum))`.
fn above_fixnums(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let integer = scope.intern(runtime, COMMON_LISP, "INTEGER")?;
    let bound = scope.root(Local::from_word(Word::fixnum(MOST_POSITIVE_FIXNUM)));
    let low = list(&mut scope, runtime, &[bound])?;
    let range = list(&mut scope, runtime, &[integer, low])?;
    Ok(scope.get(range).as_word())
}

/// The name of an array's type, or `None` for an object of another kind.
fn array_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some((element, simple)) = array_element(ctx, object)? else {
        return Ok(None);
    };
    let is_vector = array_dimensions(ctx, object)?.len() == 1;
    let general = if simple { "SIMPLE-ARRAY" } else { "ARRAY" };
    let name = match (is_vector, simple) {
        (false, _) => general,
        (true, true) => match element {
            Element::T => "SIMPLE-VECTOR",
            Element::Bit => "SIMPLE-BIT-VECTOR",
            Element::Character => "SIMPLE-BASE-STRING",
            Element::Fixnum
            | Element::Signed
            | Element::Unsigned
            | Element::Float
            | Element::Nil => return simple_vector_of_any_element(ctx, runtime).map(Some),
        },
        (true, false) => match element {
            Element::Bit => "BIT-VECTOR",
            Element::Character => "BASE-STRING",
            Element::T
            | Element::Fixnum
            | Element::Signed
            | Element::Unsigned
            | Element::Float
            | Element::Nil => "VECTOR",
        },
    };
    intern_common_lisp(ctx, runtime, name).map(Some)
}

/// `(simple-array * (*))`, which no single name stands for.
fn simple_vector_of_any_element(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let simple_array = scope.intern(runtime, COMMON_LISP, "SIMPLE-ARRAY")?;
    let star = scope.intern(runtime, COMMON_LISP, "*")?;
    let dimensions = list(&mut scope, runtime, &[star])?;
    let specifier = list(&mut scope, runtime, &[simple_array, star, dimensions])?;
    Ok(scope.get(specifier).as_word())
}

/// The type of a structure that `defstruct` registered a class for.
fn structure_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    let layout = structure_layout(ctx, object)?;
    let Some(class) = runtime.structure_class(ctx, layout) else {
        return Ok(None);
    };
    class_type(ctx, runtime, class).map(Some)
}

/// The type of a function or stream by the class that `CLASS-OF` finds, or
/// `None` in a runtime without CLOS.
fn standard_class_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some(class) = call_common_lisp(ctx, runtime, "CLASS-OF", &[object])? else {
        return Ok(None);
    };
    class_type(ctx, runtime, class).map(Some)
}

/// The proper name of `class`, or the class itself when its name denotes
/// something else. A built-in class stores its name as a string until it is
/// renamed.
fn class_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
) -> Result<Word, ObjectError> {
    // ncl-clos keeps CLASS-NAME in field 5, apart from the defining name.
    let field = if simple_vector_length(ctx, class)? > 5 {
        5
    } else {
        0
    };
    let name = simple_vector_ref(ctx, class, field)?;
    if is_string(ctx, name) {
        let name = (0..vector_length(ctx, name)?)
            .map(|index| string_ref(ctx, name, index))
            .collect::<Result<String, _>>()?;
        return intern_common_lisp(ctx, runtime, &name);
    }
    if name == Word::NIL {
        return Ok(class);
    }
    let key = runtime.structure_class_name(ctx, name)?;
    Ok(if runtime.class(ctx, &key) == Some(class) {
        name
    } else {
        class
    })
}
