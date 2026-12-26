use ncl_object::{
    ArrayElementType, Handle, LispError, List, Local, ObjectError, ObjectRef, ObjectType, Runtime,
    Scope, Sequence, ThreadContext, Word, classify_object,
};

/// Signal a type error that names the rejected value.
pub const fn type_error<T>(
    ctx: &mut ThreadContext,
    datum: Word,
    expected: ObjectType,
) -> Result<T, ObjectError> {
    ctx.set_pending_lisp_error(LispError::TypeError { datum, expected });
    Err(ObjectError::TypeError)
}

/// Read an argument that must be a sequence.
///
/// # Errors
/// Signals a type error naming the argument when it is not a sequence.
pub fn sequence_argument(ctx: &mut ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    let sequence = sequence_value(ctx, word);
    if matches!(sequence, Err(ObjectError::TypeError)) {
        return type_error(ctx, word, ObjectType::Sequence);
    }
    sequence
}

/// Read an argument that must be a list rather than any other sequence.
///
/// # Errors
/// Signals a type error naming the argument when it is not a list.
pub fn list_argument(ctx: &mut ThreadContext, word: Word) -> Result<List, ObjectError> {
    if word == Word::NIL {
        Ok(List::Nil)
    } else if word.is_cons() {
        Ok(List::Cons(ncl_object::Cons::from_word(word)))
    } else {
        type_error(ctx, word, ObjectType::Cons)
    }
}

pub fn sequence_value(ctx: &ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    if word == Word::NIL {
        return Ok(Sequence::List(List::Nil));
    }
    if word.is_cons() {
        return Ok(Sequence::List(List::Cons(ncl_object::Cons::from_word(
            word,
        ))));
    }
    match classify_object(ctx, word) {
        ObjectRef::String(value) => {
            Ok(Sequence::String(ncl_object::StringObject::from_word(value)))
        }
        ObjectRef::SimpleVector(value) => {
            Ok(Sequence::Vector(ncl_object::SimpleVector::from_word(value)))
        }
        ObjectRef::SpecializedArray(object) | ObjectRef::Array(object) => {
            if ncl_object::array_dimensions(ctx, object)?.len() != 1 {
                return Err(ObjectError::TypeError);
            }
            Ok(Sequence::Array {
                object,
                element_type: ncl_arrays::array_element_type(ctx, object)?,
            })
        }
        _ => Err(ObjectError::TypeError),
    }
}

/// The name of a symbol, or `None` for any other object.
fn symbol_text(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(None);
    };
    let name = ncl_object::symbol_name(ctx, symbol)?;
    (0..ncl_object::string_length(ctx, name)?)
        .map(|index| ncl_object::string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}

/// Whether `word` is at least `least`, or `None` when it is no integer.
fn integer_at_least(
    ctx: &ThreadContext,
    word: Word,
    least: i64,
) -> Result<Option<bool>, ObjectError> {
    Ok(match (word.as_fixnum(), classify_object(ctx, word)) {
        (Some(value), _) => Some(value >= least),
        (None, ObjectRef::Bignum(value)) => {
            let value = ncl_object::Bignum::from_word(value);
            Some(!ncl_object::bignum_sign(ctx, value)?)
        }
        (None, _) => None,
    })
}

/// Whether the lower bound `bound` of an integer type leaves only natural
/// numbers, or `None` when it is no bound: an integer, a list of one, or `*`.
fn natural_bound(ctx: &ThreadContext, bound: Word) -> Result<Option<bool>, ObjectError> {
    if !bound.is_cons() {
        return match integer_at_least(ctx, bound, 0)? {
            None if symbol_text(ctx, bound)?.as_deref() == Some("*") => Ok(Some(false)),
            natural => Ok(natural),
        };
    }
    if ncl_object::cdr(ctx, bound)? != Word::NIL {
        return Ok(None);
    }
    integer_at_least(ctx, ncl_object::car(ctx, bound)?, -1)
}

/// The upgraded type of the integer type `(name . operands)`, judged by the sign
/// of its lower bound alone. `None` when that is no well-formed integer type
/// with operands.
fn integer_element_type(
    ctx: &ThreadContext,
    name: &str,
    operands: &[Word],
) -> Result<Option<ArrayElementType>, ObjectError> {
    let natural = match (name, operands) {
        ("UNSIGNED-BYTE" | "MOD" | "SIGNED-BYTE", [size]) => integer_at_least(ctx, *size, 1)?
            .filter(|positive| *positive)
            .map(|_| name != "SIGNED-BYTE"),
        ("INTEGER", [low]) => natural_bound(ctx, *low)?,
        ("INTEGER", [low, high]) if natural_bound(ctx, *high)?.is_some() => {
            natural_bound(ctx, *low)?
        }
        (_, _) => None,
    };
    Ok(natural.map(|natural| {
        if natural {
            ArrayElementType::Unsigned
        } else {
            ArrayElementType::Signed
        }
    }))
}

fn has_fill_pointer(ctx: &ThreadContext, array: Word) -> Result<bool, ObjectError> {
    Ok(matches!(classify_object(ctx, array), ObjectRef::Array(_))
        && ncl_arrays::array_has_fill_pointer_p(ctx, array)?)
}

/// The number of elements a rank-one array holds, ignoring its fill pointer.
fn array_capacity(ctx: &ThreadContext, array: Word) -> Result<usize, ObjectError> {
    ncl_object::array_dimensions(ctx, array)?
        .first()
        .copied()
        .ok_or(ObjectError::TypeError)
}

fn array_values(ctx: &ThreadContext, array: Word) -> Result<Vec<Word>, ObjectError> {
    let length = if has_fill_pointer(ctx, array)? {
        ncl_arrays::fill_pointer(ctx, array)?
    } else {
        array_capacity(ctx, array)?
    };
    (0..length)
        .map(|index| ncl_arrays::array_row_major_ref(ctx, array, index))
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Representation {
    List,
    Vector(ArrayElementType),
}

impl Representation {
    /// The representation that satisfies both operands of an `and` type.
    fn intersection(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Vector(ArrayElementType::T), Self::Vector(element))
            | (Self::Vector(element), Self::Vector(ArrayElementType::T)) => {
                Some(Self::Vector(element))
            }
            (left, right) => (left == right).then_some(left),
        }
    }
}

/// Allocate the simple vector that represents `element_type`.
pub fn vector_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    values: &[Word],
) -> Result<Word, ObjectError> {
    match element_type {
        ArrayElementType::T => ncl_object::make_simple_vector(ctx, runtime, values),
        ArrayElementType::Character => make_text(ctx, runtime, values),
        ArrayElementType::BaseChar
        | ArrayElementType::Bit
        | ArrayElementType::Fixnum
        | ArrayElementType::Signed
        | ArrayElementType::Unsigned
        | ArrayElementType::SingleFloat
        | ArrayElementType::DoubleFloat
        | ArrayElementType::Nil => {
            ncl_object::make_specialized_array(ctx, runtime, element_type, values)
        }
    }
}

pub fn make_text(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let chars = values
        .iter()
        .map(|value| {
            value
                .as_character()
                .and_then(char::from_u32)
                .ok_or(ObjectError::TypeError)
        })
        .collect::<Result<Vec<_>, _>>()?;
    ncl_object::make_string(ctx, runtime, &chars)
}

pub fn list_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    list_from_scope(&mut scope, runtime, values).map(|result| scope.get(result).as_word())
}

pub fn list_from_scope<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Handle<'ctx>, ObjectError> {
    list_from_scope_with_tail(scope, runtime, values, Word::NIL)
}

pub fn list_from_with_tail(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
    tail: Word,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    list_from_scope_with_tail(&mut scope, runtime, values, tail)
        .map(|result| scope.get(result).as_word())
}

fn list_from_scope_with_tail<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    values: &[Word],
    tail: Word,
) -> Result<Handle<'ctx>, ObjectError> {
    let locals = values
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let handles = scope.root_many(&locals);
    let result = scope.root(Local::from_word(tail));
    handles.iter().rev().try_fold(result, |result, value| {
        scope.make_cons(runtime, *value, result)
    })
}

pub fn cell(ctx: &ThreadContext, cons: Word) -> Result<(Word, Word), ObjectError> {
    ncl_object::car(ctx, cons).and_then(|car| ncl_object::cdr(ctx, cons).map(|cdr| (car, cdr)))
}

pub mod equality;
pub mod filter;
pub mod higher_order;
pub mod keywords;
pub mod list;
pub mod list_copy_alist;
pub mod list_destructive_sets;
pub mod list_ldiff;
pub mod list_substitution;
pub mod list_tailp;
pub mod merge;
pub mod order_sets;
pub mod result_type;
pub mod selection;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::{Must, check, check_eq, is_storage_error};

    #[test]
    fn list_from_with_tail_handles_empty_values_and_storage_errors() {
        let runtime = Runtime::new().must("runtime");
        let mut unregistered = ThreadContext::new();
        check_eq(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::fixnum(42)),
            Ok(Word::fixnum(42)),
        );
        check_eq(
            list_from_with_tail(&mut unregistered, &runtime, &[], Word::NIL),
            Ok(Word::NIL),
        );
        check(is_storage_error(&list_from_with_tail(
            &mut unregistered,
            &runtime,
            &[Word::fixnum(1)],
            Word::fixnum(42),
        )));
    }

    #[test]
    fn cell_reads_both_halves_and_rejects_atoms() {
        let runtime = Runtime::new().must("runtime");
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).must("register");
        let cons = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::fixnum(2))
            .must("cons");
        check_eq(cell(&ctx, cons), Ok((Word::fixnum(1), Word::fixnum(2))));
        check_eq(cell(&ctx, Word::fixnum(1)), Err(ObjectError::TypeError));
    }
}
