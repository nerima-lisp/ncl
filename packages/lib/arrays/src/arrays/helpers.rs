use ncl_arrays::{
    ArrayElementType, array_dimensions, array_has_fill_pointer_p, array_row_major_ref, fill_pointer,
};
use ncl_object::package::Package;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    HeapRootedWord, LispError, ObjectError, ObjectRef, ObjectType, ProgramError, Runtime,
    ThreadContext, Word, car, cdr, classify_object, make_cons, simple_vector_length,
    simple_vector_ref, string_length, string_ref, symbol_package,
};

use super::symbol_text;

const fn program_error(ctx: &mut ThreadContext, error: ProgramError) -> ObjectError {
    ctx.set_pending_lisp_error(LispError::ProgramError(error));
    ObjectError::TypeError
}

/// Find the values of `names` in a keyword argument list.
///
/// Each result is the position in `options` of the value the leftmost use of
/// that keyword supplies, or `None` for an absent keyword. An odd list, a key
/// that is not a symbol, and an unknown keyword without a true
/// `:allow-other-keys` are program errors (CLHS 3.5.1).
pub(super) fn keyword_value_positions<const N: usize>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    options: &[Word],
    names: [&str; N],
) -> Result<[Option<usize>; N], ObjectError> {
    let (pairs, []) = options.as_chunks::<2>() else {
        return Err(program_error(ctx, ProgramError::OddKeywordArguments));
    };
    let keyword_package = runtime.find_package(ctx, "KEYWORD");
    let mut positions = [None; N];
    let mut allow_other_keys = None;
    let mut unknown_key = false;
    for (index, &[key, value]) in pairs.iter().enumerate() {
        let (Ok(name), Ok(package)) = (symbol_text(ctx, key), symbol_package(ctx, key)) else {
            return Err(program_error(ctx, ProgramError::UnknownKeyword));
        };
        let is_keyword = Some(package) == keyword_package;
        if is_keyword && name == "ALLOW-OTHER-KEYS" {
            allow_other_keys.get_or_insert(value != Word::NIL);
        } else if let Some((_, position)) = names
            .iter()
            .zip(&mut positions)
            .find(|(accepted, _)| is_keyword && **accepted == name)
        {
            position.get_or_insert(2 * index + 1);
        } else {
            unknown_key = true;
        }
    }
    if unknown_key && allow_other_keys != Some(true) {
        return Err(program_error(ctx, ProgramError::UnknownKeyword));
    }
    Ok(positions)
}

pub(super) fn is_array(ctx: &ThreadContext, value: Word) -> bool {
    matches!(
        classify_object(ctx, value),
        ObjectRef::Array(_)
            | ObjectRef::SpecializedArray(_)
            | ObjectRef::SimpleVector(_)
            | ObjectRef::String(_)
    )
}

/// Answer `value`, or report a type error naming it when it is not an array.
pub(super) fn array_argument(ctx: &mut ThreadContext, value: Word) -> Result<Word, ObjectError> {
    if is_array(ctx, value) {
        return Ok(value);
    }
    ctx.set_pending_lisp_error(LispError::TypeError {
        datum: value,
        expected: ObjectType::Array,
    });
    Err(ObjectError::TypeError)
}

pub(super) fn has_fill_pointer(ctx: &ThreadContext, value: Word) -> Result<bool, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Array(array) => array_has_fill_pointer_p(ctx, array),
        // check-added-lines: allow(wildcard) only the general representation stores a fill pointer.
        _ => Ok(false),
    }
}

/// Answer `value`, or report a type error naming it and the type
/// `(and vector (satisfies array-has-fill-pointer-p))`.
pub(super) fn fill_pointer_vector_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Word, ObjectError> {
    if has_fill_pointer(ctx, value)? {
        return Ok(value);
    }
    let datum = HeapRootedWord::new(ctx, value)?;
    let predicate = common_lisp_list(
        ctx,
        runtime,
        ["ARRAY-HAS-FILL-POINTER-P", "SATISFIES"],
        Word::NIL,
    )?;
    let types = make_cons(ctx, runtime, predicate, Word::NIL)?;
    let expected_type = common_lisp_list(ctx, runtime, ["VECTOR", "AND"], types)?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Err(ObjectError::TypeError)
}

/// Push the standard symbols `names` onto `tail`, the last name ending up first.
fn common_lisp_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    names: [&str; 2],
    tail: Word,
) -> Result<Word, ObjectError> {
    let list = HeapRootedWord::new(ctx, tail)?;
    for name in names {
        let symbol = common_lisp_symbol(ctx, runtime, name)?;
        list.set(make_cons(ctx, runtime, symbol, list.get())?);
    }
    Ok(list.get())
}

fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

pub(super) fn array_element_type_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
) -> Result<Word, ObjectError> {
    let name = match element_type {
        ArrayElementType::T => "T",
        ArrayElementType::Bit => "BIT",
        ArrayElementType::Character => "CHARACTER",
        ArrayElementType::BaseChar => "BASE-CHAR",
        ArrayElementType::Fixnum => "FIXNUM",
        ArrayElementType::Signed => "SIGNED-BYTE",
        ArrayElementType::Unsigned => "UNSIGNED-BYTE",
        ArrayElementType::SingleFloat => "SINGLE-FLOAT",
        ArrayElementType::DoubleFloat => "DOUBLE-FLOAT",
        ArrayElementType::Nil => return Ok(Word::NIL),
    };
    common_lisp_symbol(ctx, runtime, name)
}

pub(super) fn list_values(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut values = Vec::new();
    let mut cycle = ncl_object::cons::CdrCycle::new(list);
    while list != Word::NIL {
        values.push(car(ctx, list)?);
        list = cdr(ctx, list)?;
        if cycle.advance(list) {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(values)
}

pub(super) fn dimension_values(
    ctx: &ThreadContext,
    value: Word,
) -> Result<Vec<usize>, ObjectError> {
    let values = match value.as_fixnum() {
        Some(_) => vec![value],
        None => list_values(ctx, value)?,
    };
    values
        .into_iter()
        .map(|value| {
            usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
                .map_err(|_| ObjectError::TypeError)
        })
        .collect()
}

pub(super) fn array_shape(ctx: &ThreadContext, value: Word) -> Result<Vec<usize>, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::SimpleVector(vector) => Ok(vec![simple_vector_length(ctx, vector)?]),
        ObjectRef::String(string) => Ok(vec![string_length(ctx, string)?]),
        ObjectRef::Array(_) | ObjectRef::SpecializedArray(_) => array_dimensions(ctx, value),
        _ => Err(ObjectError::TypeError),
    }
}

/// Read a list or rank-one array as initial contents. Fill pointers limit the length.
/// Simple vectors and strings are accepted as rank-one arrays.
fn sequence_elements(ctx: &ThreadContext, value: Word) -> Result<Vec<Word>, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::SimpleVector(vector) => (0..simple_vector_length(ctx, vector)?)
            .map(|index| simple_vector_ref(ctx, vector, index))
            .collect(),
        ObjectRef::String(string) => (0..string_length(ctx, string)?)
            .map(|index| string_ref(ctx, string, index).map(|c| Word::character(u32::from(c))))
            .collect(),
        ObjectRef::Array(_) | ObjectRef::SpecializedArray(_) => {
            let may_have_fill_pointer = matches!(classify_object(ctx, value), ObjectRef::Array(_));
            array_dimensions(ctx, value)
                .and_then(|dimensions| match dimensions.as_slice() {
                    [capacity] if may_have_fill_pointer => array_has_fill_pointer_p(ctx, value)
                        .and_then(|has| {
                            if has {
                                fill_pointer(ctx, value)
                            } else {
                                Ok(*capacity)
                            }
                        }),
                    [capacity] => Ok(*capacity),
                    [] | [_, _, ..] => Err(ObjectError::TypeError),
                })
                .and_then(|length| {
                    (0..length)
                        .map(|index| array_row_major_ref(ctx, value, index))
                        .collect()
                })
        }
        ObjectRef::Cons(_) => list_values(ctx, value),
        _ if value == Word::NIL => Ok(Vec::new()),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) non-sequence contents are rejected.
    }
}

/// Flatten a `:initial-contents` structure into row-major element order,
/// validating the shape against `dimensions` at every level of nesting.
pub(super) fn flatten_initial_contents(
    ctx: &ThreadContext,
    contents: Word,
    dimensions: &[usize],
) -> Result<Vec<Word>, ObjectError> {
    fn walk(
        ctx: &ThreadContext,
        value: Word,
        dims: &[usize],
        out: &mut Vec<Word>,
    ) -> Result<(), ObjectError> {
        let Some((&expected, rest)) = dims.split_first() else {
            out.push(value);
            return Ok(());
        };
        let elements = sequence_elements(ctx, value)?;
        if elements.len() != expected {
            return Err(ObjectError::TypeError);
        }
        if rest.is_empty() {
            out.extend(elements);
        } else {
            for element in elements {
                walk(ctx, element, rest, out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(ctx, contents, dimensions, &mut out)?;
    Ok(out)
}
