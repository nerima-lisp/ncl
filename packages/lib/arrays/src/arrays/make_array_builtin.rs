use ncl_arrays::{
    ArrayElementType, ArrayOptions, array_row_major_set, make_array, make_filled_vector,
};
use ncl_object::package::truth;
use ncl_object::{
    Bignum, BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, make_simple_vector, make_specialized_array,
    make_string, validate_array_element, with_rooted_slice,
};

use super::helpers::{
    array_argument, dimension_values, flatten_initial_contents, keyword_value_positions,
    list_values,
};
use super::symbol_text;

fn named_element_type(name: &str) -> Option<ArrayElementType> {
    match name.to_ascii_uppercase().as_str() {
        "NIL" => Some(ArrayElementType::Nil),
        "T" => Some(ArrayElementType::T),
        "BIT" => Some(ArrayElementType::Bit),
        // NCL has one character repertoire, so every character type upgrades alike.
        "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR" => {
            Some(ArrayElementType::Character)
        }
        "INTEGER" | "SIGNED-BYTE" | "FIXNUM" => Some(ArrayElementType::Signed),
        "UNSIGNED-BYTE" => Some(ArrayElementType::Unsigned),
        "FLOAT" | "SHORT-FLOAT" | "SINGLE-FLOAT" => Some(ArrayElementType::SingleFloat),
        "DOUBLE-FLOAT" | "LONG-FLOAT" => Some(ArrayElementType::DoubleFloat),
        _ => None, // check-added-lines: allow(wildcard) reject unknown type names
    }
}

/// An integer, or the closest `i128` to one that does not fit.
fn saturating_integer(ctx: &ThreadContext, value: Word) -> Result<i128, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) => Ok(i128::from(value)),
        ObjectRef::Bignum(value) => {
            let value = Bignum::from_word(value);
            let negative = bignum_sign(ctx, value)?;
            let magnitude =
                bignum_limbs(ctx, value)?
                    .into_iter()
                    .rev()
                    .try_fold(0_i128, |high, limb| {
                        high.checked_mul(1 << u32::BITS)?
                            .checked_add(i128::from(limb))
                    });
            Ok(match (magnitude, negative) {
                (Some(magnitude), false) => magnitude,
                (Some(magnitude), true) => -magnitude,
                (None, false) => i128::MAX,
                (None, true) => i128::MIN,
            })
        }
        // check-added-lines: allow(wildcard) type bounds must be integers
        _ => Err(ObjectError::TypeError),
    }
}

/// The bound that `value` names, moved by `inward` when it is exclusive, or
/// `None` when it is unbounded.
fn integer_bound(
    ctx: &ThreadContext,
    value: Word,
    inward: i128,
) -> Result<Option<i128>, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Symbol(_) if symbol_text(ctx, value)? == "*" => Ok(None),
        ObjectRef::Cons(_) => match list_values(ctx, value)?.as_slice() {
            [bound] => Ok(Some(
                saturating_integer(ctx, *bound)?.saturating_add(inward),
            )),
            // check-added-lines: allow(wildcard) exclusive bounds must contain one integer.
            _ => Err(ObjectError::TypeError),
        },
        // check-added-lines: allow(wildcard) every other bound must be an integer
        _ => saturating_integer(ctx, value).map(Some),
    }
}

fn byte_size(ctx: &ThreadContext, value: Word) -> Result<(), ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Symbol(_) if symbol_text(ctx, value)? == "*" => Ok(()),
        ObjectRef::Fixnum(size) if size > 0 => Ok(()),
        ObjectRef::Bignum(value) => {
            let value = Bignum::from_word(value);
            if bignum_sign(ctx, value)? || bignum_limbs(ctx, value)?.iter().all(|limb| *limb == 0) {
                Err(ObjectError::TypeError)
            } else {
                Ok(())
            }
        }
        // check-added-lines: allow(wildcard) unsupported byte sizes are rejected
        _ => Err(ObjectError::TypeError),
    }
}

fn mod_element_type(ctx: &ThreadContext, size: Word) -> Result<ArrayElementType, ObjectError> {
    if matches!(classify_object(ctx, size), ObjectRef::Symbol(_)) {
        return Err(ObjectError::TypeError);
    }
    byte_size(ctx, size)?;
    Ok(if matches!(size.as_fixnum(), Some(1 | 2)) {
        ArrayElementType::Bit
    } else {
        ArrayElementType::Unsigned
    })
}

fn integer_element_type(
    ctx: &ThreadContext,
    lower: Option<Word>,
    upper: Option<Word>,
) -> Result<ArrayElementType, ObjectError> {
    let bound = |value: Option<Word>, inward| {
        value.map_or(Ok(None), |value| integer_bound(ctx, value, inward))
    };
    let lower = bound(lower, 1)?.unwrap_or(i128::MIN);
    let upper = bound(upper, -1)?.unwrap_or(i128::MAX);
    Ok(if lower > upper {
        ArrayElementType::Nil
    } else if lower < 0 {
        ArrayElementType::Signed
    } else if upper <= 1 {
        ArrayElementType::Bit
    } else {
        ArrayElementType::Unsigned
    })
}

fn mod_element(value: Word, modulus: Word, ctx: &ThreadContext) -> Result<bool, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) if value >= 0 => match classify_object(ctx, modulus) {
            ObjectRef::Fixnum(modulus) => Ok(value < modulus),
            ObjectRef::Bignum(_) => Ok(true),
            // The parsed MOD size is a positive integer.
            // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive.
            _ => Err(ObjectError::TypeError),
        },
        ObjectRef::Bignum(value) if !bignum_sign(ctx, Bignum::from_word(value))? => {
            let ObjectRef::Bignum(modulus) = classify_object(ctx, modulus) else {
                return Ok(false);
            };
            let value_limbs = bignum_limbs(ctx, Bignum::from_word(value))?;
            let modulus_limbs = bignum_limbs(ctx, Bignum::from_word(modulus))?;
            Ok(value_limbs.len() < modulus_limbs.len()
                || (value_limbs.len() == modulus_limbs.len()
                    && value_limbs.iter().rev().cmp(modulus_limbs.iter().rev())
                        == std::cmp::Ordering::Less))
        }
        // MOD contains only non-negative integers.
        // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive.
        _ => Ok(false),
    }
}

fn fast_element_type_designator(
    ctx: &ThreadContext,
    designator: Word,
) -> Result<(ArrayElementType, Option<Word>), ObjectError> {
    match classify_object(ctx, designator) {
        ObjectRef::Symbol(_) => Ok((
            named_element_type(&symbol_text(ctx, designator)?).ok_or(ObjectError::TypeError)?,
            None,
        )),
        ObjectRef::Cons(_) => {
            let parts = list_values(ctx, designator)?;
            match parts.as_slice() {
                [name] => match symbol_text(ctx, *name)?.to_ascii_uppercase().as_str() {
                    "INTEGER" => Ok((integer_element_type(ctx, None, None)?, None)),
                    "SIGNED-BYTE" => Ok((ArrayElementType::Signed, None)),
                    "UNSIGNED-BYTE" => Ok((ArrayElementType::Unsigned, None)),
                    _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported element type names
                },
                [name, width] => {
                    let name = symbol_text(ctx, *name)?.to_ascii_uppercase();
                    match name.as_str() {
                        "INTEGER" => Ok((integer_element_type(ctx, Some(*width), None)?, None)),
                        "MOD" => Ok((mod_element_type(ctx, *width)?, Some(*width))),
                        "SIGNED-BYTE" => {
                            byte_size(ctx, *width)?;
                            Ok((ArrayElementType::Signed, None))
                        }
                        "UNSIGNED-BYTE" => {
                            byte_size(ctx, *width)?;
                            Ok(if *width == Word::fixnum(1) {
                                (ArrayElementType::Bit, None)
                            } else {
                                (ArrayElementType::Unsigned, None)
                            })
                        }
                        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported element type names
                    }
                }
                [name, lower, upper]
                    if symbol_text(ctx, *name)?.eq_ignore_ascii_case("INTEGER") =>
                {
                    Ok((integer_element_type(ctx, Some(*lower), Some(*upper))?, None))
                }
                _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject malformed type lists
            }
        }
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) reject unsupported designators
    }
}

pub(super) fn element_type_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
) -> Result<(ArrayElementType, Option<Word>), ObjectError> {
    let designator = ncl_object::HeapRootedWord::new(ctx, designator)?;
    if let Ok(element_type) = fast_element_type_designator(ctx, designator.get()) {
        return Ok(element_type);
    }
    let expanded = ncl_types::expand_deftype_specifier(ctx, runtime, designator.get())?;
    let expanded = ncl_object::HeapRootedWord::new(ctx, expanded)?;
    if let Ok(element_type) = fast_element_type_designator(ctx, expanded.get()) {
        return Ok(element_type);
    }
    let specifier = ncl_types::parse_type_specifier_with_runtime(ctx, runtime, expanded.get())?;

    if contains_unexpanded_deftype(&specifier) {
        return Err(ObjectError::TypeError);
    }
    let element = ncl_types::upgraded_element(&specifier).unwrap_or(ncl_types::Element::T);
    let element_type = element.array_element_type();
    // The type model holds one set of floats, so the name tells them apart.
    if element_type == ArrayElementType::SingleFloat
        && expanded.get().is_cons()
        && matches!(
            symbol_text(ctx, ncl_object::car(ctx, expanded.get())?)?
                .to_ascii_uppercase()
                .as_str(),
            "DOUBLE-FLOAT" | "LONG-FLOAT"
        )
    {
        return Ok((ArrayElementType::DoubleFloat, None));
    }
    Ok((element_type, None))
}

fn contains_unexpanded_deftype(specifier: &ncl_types::TypeSpecifier) -> bool {
    match specifier {
        ncl_types::TypeSpecifier::Deftype { name, args } => match name.as_str() {
            "MOD" => {
                !matches!(args.as_slice(), [ncl_types::Value::Integer(modulus)] if *modulus > 0)
            }
            "SIGNED-BYTE" | "UNSIGNED-BYTE" => {
                !args.is_empty()
                    && !matches!(args.as_slice(), [ncl_types::Value::Integer(size)] if *size >= 0)
            }
            _ => true, // check-added-lines: allow(wildcard) unknown deftype names still need expansion
        },
        ncl_types::TypeSpecifier::Or(specifiers)
        | ncl_types::TypeSpecifier::And(specifiers)
        | ncl_types::TypeSpecifier::Values(specifiers) => {
            specifiers.iter().any(contains_unexpanded_deftype)
        }
        ncl_types::TypeSpecifier::Not(specifier) => contains_unexpanded_deftype(specifier),
        ncl_types::TypeSpecifier::Array { element_type, .. }
        | ncl_types::TypeSpecifier::Vector { element_type, .. } => element_type
            .as_deref()
            .is_some_and(contains_unexpanded_deftype),
        ncl_types::TypeSpecifier::Cons { car, cdr } => {
            contains_unexpanded_deftype(car) || contains_unexpanded_deftype(cdr)
        }
        ncl_types::TypeSpecifier::Function {
            lambda_list,
            return_type,
        } => {
            lambda_list.iter().any(contains_unexpanded_deftype)
                || contains_unexpanded_deftype(return_type)
        }
        _ => false, // check-added-lines: allow(wildcard) remaining forms have no nested specifiers
    }
}

pub(super) fn upgraded_array_element_type_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let (element_type, _) = element_type_designator(ctx, runtime, designator)?;
    super::helpers::array_element_type_symbol(ctx, runtime, element_type)
}

fn character_value(value: Word) -> Result<char, ObjectError> {
    value
        .as_character()
        .and_then(char::from_u32)
        .ok_or(ObjectError::TypeError)
}

/// NCL represents a simple general, character, bit, or nil vector without array
/// metadata. Other element types stay general arrays: their values can be heap
/// objects, which an image cannot save from a specialized array.
const fn has_simple_representation(element_type: ArrayElementType) -> bool {
    matches!(
        element_type,
        ArrayElementType::T
            | ArrayElementType::Character
            | ArrayElementType::BaseChar
            | ArrayElementType::Bit
            | ArrayElementType::Nil
    )
}

/// Allocate a vector for which [`has_simple_representation`] holds and that is
/// not adjustable, displaced, or fill-pointered.
fn make_simple_representation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element_type: ArrayElementType,
    values: &[Word],
) -> Result<Word, ObjectError> {
    match element_type {
        ArrayElementType::T => make_simple_vector(ctx, runtime, values),
        ArrayElementType::Character | ArrayElementType::BaseChar => {
            let characters = values
                .iter()
                .copied()
                .map(character_value)
                .collect::<Result<Vec<_>, _>>()?;
            make_string(ctx, runtime, &characters)
        }
        ArrayElementType::Bit | ArrayElementType::Nil => {
            make_specialized_array(ctx, runtime, element_type, values)
        }
        ArrayElementType::Fixnum
        | ArrayElementType::Signed
        | ArrayElementType::Unsigned
        | ArrayElementType::SingleFloat
        | ArrayElementType::DoubleFloat => Err(ObjectError::Layout),
    }
}

/// `:fill-pointer` is nil for none, t for the vector's length, or an index.
pub(super) fn fill_pointer_option(
    value: Word,
    dimensions: &[usize],
) -> Result<Option<usize>, ObjectError> {
    if value == Word::NIL {
        return Ok(None);
    }
    if value == truth() {
        return match dimensions {
            &[length] => Ok(Some(length)),
            // check-added-lines: allow(wildcard) only vectors have fill pointers.
            _ => Err(ObjectError::TypeError),
        };
    }
    usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map(Some)
        .map_err(|_| ObjectError::TypeError)
}

/// The `:displaced-index-offset` argument, zero when absent.
pub(super) fn displacement_offset(value: Option<Word>) -> Result<usize, ObjectError> {
    value.map_or(Ok(0), |value| {
        usize::try_from(value.as_fixnum().ok_or(ObjectError::TypeError)?)
            .map_err(|_| ObjectError::TypeError)
    })
}

fn check_modulus(ctx: &ThreadContext, modulus: Word, values: &[Word]) -> Result<(), ObjectError> {
    for &value in values {
        if !mod_element(value, modulus, ctx)? {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(())
}

pub(super) fn make_array_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let dimensions = dimension_values(ctx, args.required(0)?)?;
    let options = &args.as_slice()[1..]; // check-added-lines: allow(index) options trail the dimensions argument
    // Upgrading an element type can run Lisp code, so the options are rooted
    // and their values are read after it.
    with_rooted_slice(ctx, options, |ctx, options| {
        let [
            element_type,
            initial_element,
            initial_contents,
            adjustable,
            fill_pointer,
            displaced_to,
            displaced_index_offset,
        ] = keyword_value_positions(
            ctx,
            runtime,
            options,
            [
                "ELEMENT-TYPE",
                "INITIAL-ELEMENT",
                "INITIAL-CONTENTS",
                "ADJUSTABLE",
                "FILL-POINTER",
                "DISPLACED-TO",
                "DISPLACED-INDEX-OFFSET",
            ],
        )?;
        let (element_type, modulus) = element_type
            .and_then(|position| options.get(position).copied())
            .map_or(Ok((ArrayElementType::T, None)), |designator| {
                element_type_designator(ctx, runtime, designator)
            })?;
        let option =
            |position: Option<usize>| position.and_then(|index| options.get(index).copied());
        let supplied = |position| option(position).filter(|value| *value != Word::NIL);
        let initial_element = option(initial_element)
            .map(|element| validate_array_element(ctx, element_type, element))
            .transpose()?;
        let default_element = element_type.default_initial_element();
        let displaced_to = supplied(displaced_to)
            .map(|value| array_argument(ctx, value))
            .transpose()?;
        let array_options = ArrayOptions {
            element_type,
            initial_element: initial_element.unwrap_or(default_element),
            adjustable: supplied(adjustable).is_some(),
            fill_pointer: option(fill_pointer)
                .map_or(Ok(None), |value| fill_pointer_option(value, &dimensions))?,
            displaced_to,
            displaced_index_offset: displacement_offset(option(displaced_index_offset))?,
        };
        let contents = option(initial_contents)
            .map(|contents| flatten_initial_contents(ctx, contents, &dimensions))
            .transpose()?;
        // CLHS 7.2 for MAKE-ARRAY: it is an error to supply both :initial-element
        // and :initial-contents, or an offset without a displacement target.
        if initial_element.is_some() && contents.is_some()
            || array_options.displaced_to.is_none() && array_options.displaced_index_offset != 0
        {
            return Err(ObjectError::TypeError);
        }
        if let Some(modulus) = modulus {
            check_modulus(ctx, modulus, initial_element.as_slice())?;
            check_modulus(ctx, modulus, contents.as_deref().unwrap_or_default())?;
        }
        construct_array(
            ctx,
            runtime,
            &dimensions,
            array_options,
            contents.as_deref(),
        )
    })
}

fn construct_array(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dimensions: &[usize],
    options: ArrayOptions,
    contents: Option<&[Word]>,
) -> Result<Word, ObjectError> {
    if let &[length] = dimensions
        && has_simple_representation(options.element_type)
        && !options.adjustable
        && options.fill_pointer.is_none()
        && options.displaced_to.is_none()
    {
        return match contents {
            Some(values) => make_simple_representation(ctx, runtime, options.element_type, values),
            None => make_filled_vector(
                ctx,
                runtime,
                options.element_type,
                length,
                options.initial_element,
            ),
        };
    }
    let Some(contents) = contents else {
        return make_array(ctx, runtime, dimensions, options);
    };
    with_rooted_slice(ctx, contents, |ctx, rooted| {
        let array = make_array(ctx, runtime, dimensions, options)?;
        for (index, value) in rooted.iter().enumerate() {
            array_row_major_set(ctx, array, index, *value)?;
        }
        Ok(array)
    })
}
