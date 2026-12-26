//! `COERCE`.

#[path = "builtins_coerce_numbers.rs"]
mod numbers;

use crate::typeset::{Element, upgraded_element};
use crate::{ArrayDimension, ArrayDimensions, NamedType, TypeSpecifier, typep};
use ncl_arrays::{array_row_major_ref, is_string, vector_length};
use ncl_object::{
    ArrayElementType, BuiltinArgs, FunctionObject, HeapRootedWord, Local, MultipleValues,
    ObjectError, ObjectRef, Runtime, Scope, ThreadContext, Word, car, cdr, classify_object,
    make_simple_vector, make_specialized_array, make_string, string_ref, symbol_function,
    symbol_is_macro, symbol_is_special_operator, symbol_name, validate_array_element,
};

use numbers::{ComplexPart, coerce_to_complex, coerce_to_float, complex_part};

pub(super) fn coerce_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // Expanding a `deftype` and compiling a lambda expression run Lisp code.
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let expanded = crate::expand_deftype_specifier(ctx, runtime, args.required(1)?)
        .map_err(|_| ObjectError::TypeError)?;
    let expanded = HeapRootedWord::new(ctx, expanded)?;
    let spec = crate::parse_type_specifier_with_runtime(ctx, runtime, expanded.get())
        .map_err(|_| ObjectError::TypeError)?;
    if is_of_type(ctx, runtime, object.get(), expanded.get(), &spec)? {
        return Ok(object.get());
    }
    coerce_to(ctx, runtime, object.get(), &spec)
}

/// `TYPEP`, deferring to the Lisp function for what this crate cannot decide,
/// such as a class that only CLOS can relate to the object's class.
fn is_of_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    type_word: Word,
    spec: &TypeSpecifier,
) -> Result<bool, ObjectError> {
    let object = HeapRootedWord::new(ctx, object)?;
    let type_word = HeapRootedWord::new(ctx, type_word)?;
    match typep(ctx, runtime, object.get(), spec) {
        Ok(answer) => Ok(answer),
        Err(crate::TypeError::Object(error)) => Err(error),
        Err(_) => call_common_lisp(ctx, runtime, "TYPEP", &[object.get(), type_word.get()])
            .map(|answer| answer.is_some_and(|answer| answer != Word::NIL)),
    }
}

/// Call a `COMMON-LISP` function that another crate defines, or `None` when
/// this runtime has no definition of it.
pub(super) fn call_common_lisp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Option<Word>, ObjectError> {
    let Some(function) = runtime
        .function(ctx, "COMMON-LISP", name)
        .and_then(|word| FunctionObject::try_from(word).ok())
    else {
        return Ok(None);
    };
    runtime.call_builtin(ctx, function, args).map(Some)
}

fn coerce_to(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    spec: &TypeSpecifier,
) -> Result<Word, ObjectError> {
    if let Some((element, length)) = vector_target(spec) {
        return coerce_to_vector(ctx, runtime, object, element, length);
    }
    match spec {
        TypeSpecifier::Named(named) => coerce_to_named(ctx, runtime, object, *named),
        TypeSpecifier::Complex(part) => coerce_to_complex(ctx, runtime, object, complex_part(part)),
        TypeSpecifier::Function { .. } => coerce_to_function(ctx, runtime, object),
        TypeSpecifier::Vector { .. }
        | TypeSpecifier::Array { .. }
        | TypeSpecifier::IntegerRange { .. }
        | TypeSpecifier::NumberRange { .. }
        | TypeSpecifier::Or(_)
        | TypeSpecifier::And(_)
        | TypeSpecifier::Not(_)
        | TypeSpecifier::Member(_)
        | TypeSpecifier::Eql(_)
        | TypeSpecifier::Satisfies(_)
        | TypeSpecifier::Cons { .. }
        | TypeSpecifier::Values(_)
        | TypeSpecifier::Deftype { .. }
        | TypeSpecifier::Class(_) => Err(ObjectError::TypeError),
    }
}

/// The element type and required length of a result type that names vectors.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only array specifiers and the union for a sized string name vectors."
)]
fn vector_target(spec: &TypeSpecifier) -> Option<(Element, Option<usize>)> {
    let exact = |dimension: &ArrayDimension| match dimension {
        ArrayDimension::Exact(length) => Some(*length),
        _ => None, // check-added-lines: allow(wildcard) `*` leaves the length open
    };
    let element = |element: &Option<Box<TypeSpecifier>>| {
        element
            .as_deref()
            .and_then(upgraded_element)
            .unwrap_or(Element::T)
    };
    Some(match spec {
        TypeSpecifier::Named(named) => match named {
            NamedType::Vector
            | NamedType::SimpleVector
            | NamedType::Array
            | NamedType::SimpleArray => (Element::T, None),
            NamedType::String
            | NamedType::SimpleString
            | NamedType::BaseString
            | NamedType::SimpleBaseString => (Element::Character, None),
            NamedType::BitVector | NamedType::SimpleBitVector => (Element::Bit, None),
            _ => return None, // check-added-lines: allow(wildcard) other names are not vectors
        },
        TypeSpecifier::Vector { element_type, size } => {
            (element(element_type), size.as_ref().and_then(exact))
        }
        TypeSpecifier::Array {
            element_type,
            dimensions,
            ..
        } => {
            let length = match dimensions {
                None | Some(ArrayDimensions::Wild | ArrayDimensions::Rank(1)) => None,
                Some(ArrayDimensions::Ranks(ranks)) => match ranks.as_slice() {
                    [dimension] => exact(dimension),
                    _ => return None, // check-added-lines: allow(wildcard) not a vector
                },
                Some(_) => return None, // check-added-lines: allow(wildcard) not a vector
            };
            (element(element_type), length)
        }
        TypeSpecifier::Or(members) => {
            let [string, empty] = members.as_slice() else {
                return None;
            };
            let target = vector_target(string)?;
            if target.0 != Element::Character || vector_target(empty)? != (Element::Nil, target.1) {
                return None;
            }
            target
        }
        _ => return None, // check-added-lines: allow(wildcard) not a vector
    })
}

fn coerce_to_named(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    named: NamedType,
) -> Result<Word, ObjectError> {
    match named {
        NamedType::List => coerce_to_list(ctx, runtime, object),
        NamedType::Character
        | NamedType::BaseChar
        | NamedType::StandardChar
        | NamedType::ExtendedChar => coerce_to_character(ctx, object),
        NamedType::Float
        | NamedType::ShortFloat
        | NamedType::SingleFloat
        | NamedType::DoubleFloat
        | NamedType::LongFloat => coerce_to_float(ctx, runtime, object),
        NamedType::Complex => coerce_to_complex(ctx, runtime, object, ComplexPart::Any),
        NamedType::Function | NamedType::CompiledFunction => {
            coerce_to_function(ctx, runtime, object)
        }
        NamedType::Vector
        | NamedType::SimpleVector
        | NamedType::Array
        | NamedType::SimpleArray
        | NamedType::String
        | NamedType::SimpleString
        | NamedType::BaseString
        | NamedType::SimpleBaseString
        | NamedType::BitVector
        | NamedType::SimpleBitVector
        | NamedType::T
        | NamedType::Nil
        | NamedType::Boolean
        | NamedType::Symbol
        | NamedType::Keyword
        | NamedType::Package
        | NamedType::Cons
        | NamedType::Null
        | NamedType::Atom
        | NamedType::Number
        | NamedType::Real
        | NamedType::Rational
        | NamedType::Integer
        | NamedType::Fixnum
        | NamedType::Bignum
        | NamedType::Ratio
        | NamedType::Bit
        | NamedType::Sequence
        | NamedType::HashTable
        | NamedType::Stream
        | NamedType::RandomState
        | NamedType::Restart
        | NamedType::Structure
        | NamedType::ValuesType => Err(ObjectError::TypeError),
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only lists and vectors have sequence elements."
)]
fn sequence_elements(ctx: &ThreadContext, object: Word) -> Result<Vec<Word>, ObjectError> {
    match classify_object(ctx, object) {
        ObjectRef::SimpleVector(_)
        | ObjectRef::String(_)
        | ObjectRef::SpecializedArray(_)
        | ObjectRef::Array(_) => (0..vector_length(ctx, object)?)
            .map(|index| array_row_major_ref(ctx, object, index))
            .collect(),
        ObjectRef::Cons(_) => list_elements(ctx, object),
        _ if object == Word::NIL => Ok(Vec::new()),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) only sequences have elements.
    }
}

fn list_elements(ctx: &ThreadContext, mut cursor: Word) -> Result<Vec<Word>, ObjectError> {
    let mut result = Vec::new();
    while cursor != Word::NIL {
        if !cursor.is_cons() {
            return Err(ObjectError::TypeError);
        }
        result.push(car(ctx, cursor)?);
        cursor = cdr(ctx, cursor)?;
    }
    Ok(result)
}

fn list_from(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let locals = values
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let handles = scope.root_many(&locals);
    let mut result = scope.root(Local::from_word(Word::NIL));
    for value in handles.iter().rev() {
        result = scope.make_cons(runtime, *value, result)?;
    }
    Ok(scope.get(result).as_word())
}

fn coerce_to_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    let elements = sequence_elements(ctx, object)?;
    list_from(ctx, runtime, &elements)
}

fn coerce_to_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    element: Element,
    length: Option<usize>,
) -> Result<Word, ObjectError> {
    let elements = sequence_elements(ctx, object)?;
    if length.is_some_and(|length| length != elements.len()) {
        return Err(ObjectError::TypeError);
    }
    match element {
        Element::Character => {
            let chars = elements
                .iter()
                .map(|word| {
                    word.as_character()
                        .and_then(char::from_u32)
                        .ok_or(ObjectError::TypeError)
                })
                .collect::<Result<Vec<_>, _>>()?;
            make_string(ctx, runtime, &chars)
        }
        Element::Bit => make_specialized_array(ctx, runtime, ArrayElementType::Bit, &elements),
        Element::Nil => make_specialized_array(ctx, runtime, ArrayElementType::Nil, &elements),
        Element::T => make_simple_vector(ctx, runtime, &elements),
        Element::Fixnum => checked_vector(ctx, runtime, ArrayElementType::Fixnum, &elements),
        Element::Signed => checked_vector(ctx, runtime, ArrayElementType::Signed, &elements),
        Element::Unsigned => checked_vector(ctx, runtime, ArrayElementType::Unsigned, &elements),
        Element::Float => {
            let all_floats = elements
                .iter()
                .all(|word| matches!(classify_object(ctx, *word), ObjectRef::DoubleFloat(_)));
            if !all_floats {
                return Err(ObjectError::TypeError);
            }
            make_simple_vector(ctx, runtime, &elements)
        }
    }
}

/// A general vector whose elements all satisfy `element_type`.
fn checked_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    elements: &[Word],
) -> Result<Word, ObjectError> {
    for element in elements {
        validate_array_element(ctx, element_type, *element)?;
    }
    make_simple_vector(ctx, runtime, elements)
}

/// A character designator: a character name of length one.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only strings and symbols name characters."
)]
fn coerce_to_character(ctx: &ThreadContext, object: Word) -> Result<Word, ObjectError> {
    if object == Word::TRUE {
        return Ok(Word::character(u32::from('T')));
    }
    let name = match classify_object(ctx, object) {
        ObjectRef::Symbol(_) if object != Word::NIL => symbol_name(ctx, object)?,
        _ => object, // check-added-lines: allow(wildcard) rejected below unless it is a string
    };
    if !is_string(ctx, name) || vector_length(ctx, name)? != 1 {
        return Err(ObjectError::TypeError);
    }
    array_row_major_ref(ctx, name, 0)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only functions, function names, and lambda expressions convert."
)]
fn coerce_to_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    match classify_object(ctx, object) {
        ObjectRef::Function(_) | ObjectRef::Closure(_) => Ok(object),
        ObjectRef::Symbol(_) if object != Word::NIL => {
            let function = symbol_function(ctx, object)?;
            let is_unbound = function == Word::UNBOUND; // check-added-lines: allow(unbound) sentinel check
            // CLHS `COERCE` also rejects a macro or special operator name.
            if is_unbound
                || symbol_is_macro(ctx, object)?
                || symbol_is_special_operator(ctx, object)?
            {
                Err(ObjectError::TypeError)
            } else {
                Ok(function)
            }
        }
        // `(compile nil lambda-expression)` also works in the null lexical environment.
        ObjectRef::Cons(_) if is_lambda_expression(ctx, object)? => {
            call_common_lisp(ctx, runtime, "COMPILE", &[Word::NIL, object])?
                .ok_or(ObjectError::UndefinedFunction)
        }
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) only function designators convert.
    }
}

fn is_lambda_expression(ctx: &ThreadContext, object: Word) -> Result<bool, ObjectError> {
    let head = car(ctx, object)?;
    if !matches!(classify_object(ctx, head), ObjectRef::Symbol(_)) {
        return Ok(false);
    }
    let name = symbol_name(ctx, head)?;
    Ok(vector_length(ctx, name)? == "LAMBDA".len()
        && "LAMBDA".chars().enumerate().all(|(index, expected)| {
            string_ref(ctx, name, index).is_ok_and(|found| found == expected)
        }))
}
