//! Object-independent parser for type specifier forms.

use crate::{
    ArrayDimension, ArrayDimensions, IntegerBound, NamedType, NumberKind, ObjectKind, RealBound,
    TypeError, TypeSpecifier, Value,
};

/// A runtime-independent type specifier form.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TypeForm {
    /// An upper-case symbol name.
    Symbol(String),
    /// A proper list of forms.
    List(Vec<Self>),
    /// A registered runtime class name.
    Class(String),
    /// A non-symbol object value.
    Value(Value),
}

/// Parse a runtime-independent form into a type specifier.
pub(crate) fn parse_type_form(form: TypeForm) -> Result<TypeSpecifier, TypeError> {
    match form {
        TypeForm::Symbol(name) => Ok(named_or_deftype(name)),
        TypeForm::Class(name) => Ok(TypeSpecifier::Class(name)),
        TypeForm::List(items) => parse_list(&items),
        TypeForm::Value(Value::Nil) => Ok(TypeSpecifier::Named(NamedType::Nil)),
        TypeForm::Value(Value::True) => Ok(TypeSpecifier::Named(NamedType::T)),
        TypeForm::Value(_) => Err(TypeError::InvalidForm),
    }
}

fn named_or_deftype(name: String) -> TypeSpecifier {
    match name.as_str() {
        "SIGNED-BYTE" => TypeSpecifier::Named(NamedType::Integer),
        "UNSIGNED-BYTE" => integer_range(0, None),
        "BIT" => integer_range(0, Some(1)),
        _ => atomic_type(name), // check-added-lines: allow(wildcard) names are open strings
    }
}

fn atomic_type(name: String) -> TypeSpecifier {
    NamedType::from_name(&name).map_or_else(
        || TypeSpecifier::Deftype {
            name,
            args: Vec::new(),
        },
        TypeSpecifier::Named,
    )
}

const fn integer_range(low: i128, high: Option<i128>) -> TypeSpecifier {
    TypeSpecifier::IntegerRange {
        low: IntegerBound::Inclusive(low),
        high: match high {
            Some(high) => IntegerBound::Inclusive(high),
            None => IntegerBound::Unbounded,
        },
    }
}

fn parse_list(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let Some(TypeForm::Symbol(operator)) = items.first() else {
        return Err(TypeError::InvalidForm);
    };
    let (_, tail) = items.split_first().ok_or(TypeError::InvalidForm)?;
    // `(name)` means `name` for every atomic type, such as `(string)`.
    if tail.is_empty()
        && !matches!(
            operator.as_str(),
            "OR" | "AND" | "MEMBER" | "VALUES" | "FUNCTION"
        )
    {
        let atomic = named_or_deftype(operator.clone());
        if !matches!(atomic, TypeSpecifier::Deftype { .. }) {
            return Ok(atomic);
        }
    }
    match operator.as_str() {
        "INTEGER" => parse_integer_range(tail),
        "REAL" => parse_number_range(tail, NumberKind::Real),
        "RATIONAL" => parse_number_range(tail, NumberKind::Rational),
        "FLOAT" | "SHORT-FLOAT" | "SINGLE-FLOAT" | "DOUBLE-FLOAT" | "LONG-FLOAT" => {
            parse_number_range(tail, NumberKind::Float)
        }
        "SIGNED-BYTE" | "UNSIGNED-BYTE" | "MOD" => parse_byte_range(operator, tail),
        "STRING" => parse_sized_string(tail, false),
        "SIMPLE-STRING" => parse_sized_string(tail, true),
        "BASE-STRING" | "SIMPLE-BASE-STRING" => {
            let element = TypeSpecifier::Named(NamedType::Character);
            parse_sized_vector(tail, element, operator.starts_with("SIMPLE"))
        }
        "BIT-VECTOR" => parse_sized_vector(tail, TypeSpecifier::Named(NamedType::Bit), false),
        "SIMPLE-BIT-VECTOR" => parse_sized_vector(tail, TypeSpecifier::Named(NamedType::Bit), true),
        "SIMPLE-VECTOR" => parse_sized_vector(tail, TypeSpecifier::Named(NamedType::T), true),
        "COMPLEX" => parse_complex(tail),
        "OR" => parse_many(tail, TypeSpecifier::Or),
        "AND" => parse_many(tail, TypeSpecifier::And),
        "VALUES" => parse_many(tail, TypeSpecifier::Values),
        "NOT" => Ok(TypeSpecifier::Not(Box::new(parse_single_type(tail)?))),
        "MEMBER" => Ok(TypeSpecifier::Member(parse_values(tail)?)),
        "EQL" => Ok(TypeSpecifier::Eql(parse_single_value(tail)?)),
        "SATISFIES" => parse_satisfies(tail),
        "CONS" => parse_cons(tail),
        "ARRAY" => parse_array(tail, false),
        "SIMPLE-ARRAY" => parse_array(tail, true),
        "VECTOR" => parse_vector(tail),
        "FUNCTION" => parse_function(tail),
        _ => Ok(TypeSpecifier::Deftype {
            name: operator.clone(),
            args: parse_values(tail)?,
        }),
    }
}

fn parse_complex(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let part = single(items)?;
    if is_star(part) {
        return Ok(TypeSpecifier::Named(NamedType::Complex));
    }
    Ok(TypeSpecifier::Complex(Box::new(parse_type_form(
        part.clone(),
    )?)))
}

fn parse_number_range(items: &[TypeForm], kind: NumberKind) -> Result<TypeSpecifier, TypeError> {
    let (low, rest) = parse_real_bound(items)?;
    let (high, rest) = parse_real_bound(rest)?;
    expect_empty(rest)?;
    Ok(TypeSpecifier::NumberRange { kind, low, high })
}

fn parse_real_bound(items: &[TypeForm]) -> Result<(RealBound, &[TypeForm]), TypeError> {
    let Some((first, rest)) = items.split_first() else {
        return Ok((RealBound::Unbounded, items));
    };
    let bound = match first {
        _ if is_star(first) => RealBound::Unbounded,
        TypeForm::Value(value) => RealBound::Inclusive(value.clone()),
        TypeForm::List(values) => RealBound::Exclusive(as_value(single(values)?)?),
        TypeForm::Symbol(_) | TypeForm::Class(_) => return Err(TypeError::InvalidForm),
    };
    Ok((bound, rest))
}

/// `(unsigned-byte s)`, `(signed-byte s)` and `(mod n)` as integer ranges.
fn parse_byte_range(operator: &str, items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let argument = single(items)?;
    if is_star(argument) && operator != "MOD" {
        return Ok(named_or_deftype(operator.to_owned()));
    }
    let size = as_integer(argument)
        .filter(|size| *size > 0)
        .ok_or(TypeError::InvalidForm)?;
    let power = |exponent: i64| {
        u32::try_from(exponent)
            .ok()
            .and_then(|exponent| 1_i128.checked_shl(exponent))
            .filter(|power| *power > 0)
    };
    let range = match operator {
        "MOD" => Some((0, i128::from(size) - 1)),
        "SIGNED-BYTE" => power(size - 1).map(|half| (-half, half - 1)),
        _ => power(size).map(|limit| (0, limit - 1)), // check-added-lines: allow(wildcard) the caller passes only UNSIGNED-BYTE here
    };
    // A width beyond the bound representation stays undecided.
    Ok(range.map_or_else(
        || TypeSpecifier::Deftype {
            name: operator.to_owned(),
            args: vec![Value::Integer(size)],
        },
        |(low, high)| integer_range(low, Some(high)),
    ))
}

/// `(string size)`. CLHS STRING: the union of the vectors whose element type is
/// a subtype of `character`, which `nil` is too.
fn parse_sized_string(items: &[TypeForm], simple: bool) -> Result<TypeSpecifier, TypeError> {
    [NamedType::Character, NamedType::Nil]
        .into_iter()
        .map(|element| parse_sized_vector(items, TypeSpecifier::Named(element), simple))
        .collect::<Result<_, _>>()
        .map(TypeSpecifier::Or)
}

/// `(base-string size)` and its relatives: a vector of a fixed element type.
fn parse_sized_vector(
    items: &[TypeForm],
    element: TypeSpecifier,
    simple: bool,
) -> Result<TypeSpecifier, TypeError> {
    let size = parse_array_dimension(single(items)?)?;
    Ok(TypeSpecifier::Array {
        element_type: Some(Box::new(element)),
        dimensions: Some(ArrayDimensions::Ranks(vec![size])),
        simple,
    })
}

fn parse_integer_range(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let (low, rest) = parse_bound(items)?;
    let (high, rest) = parse_bound(rest)?;
    expect_empty(rest)?;
    Ok(TypeSpecifier::IntegerRange { low, high })
}

fn parse_bound(items: &[TypeForm]) -> Result<(IntegerBound, &[TypeForm]), TypeError> {
    let Some((first, rest)) = items.split_first() else {
        return Ok((IntegerBound::Unbounded, items));
    };
    let bound = if is_star(first) {
        IntegerBound::Unbounded
    } else if let Some(value) = as_integer(first) {
        IntegerBound::Inclusive(i128::from(value))
    } else if let TypeForm::List(values) = first {
        IntegerBound::Exclusive(i128::from(as_single_integer(values)?))
    } else {
        return Err(TypeError::InvalidForm);
    };
    Ok((bound, rest))
}

fn parse_many(
    items: &[TypeForm],
    wrap: fn(Vec<TypeSpecifier>) -> TypeSpecifier,
) -> Result<TypeSpecifier, TypeError> {
    items
        .iter()
        .map(|item| parse_type_form(item.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map(wrap)
}

fn parse_single_type(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    parse_type_form(single(items)?.clone())
}
fn parse_values(items: &[TypeForm]) -> Result<Vec<Value>, TypeError> {
    items.iter().map(as_value).collect()
}
fn parse_single_value(items: &[TypeForm]) -> Result<Value, TypeError> {
    as_value(single(items)?)
}

fn parse_satisfies(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let TypeForm::Value(predicate) = single(items)? else {
        return Err(TypeError::InvalidForm);
    };
    match predicate {
        Value::Nil
        | Value::True
        | Value::Symbol(_)
        | Value::Object {
            kind: ObjectKind::Symbol | ObjectKind::Keyword,
            ..
        } => Ok(TypeSpecifier::Satisfies(predicate.clone())),
        Value::Integer(_)
        | Value::Character(_)
        | Value::String(_)
        | Value::Keyword(_)
        | Value::Float(_)
        | Value::Ratio { .. }
        | Value::Object { .. }
        | Value::Opaque(_) => Err(TypeError::CannotInvoke(predicate.clone())),
    }
}

fn parse_cons(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let (rest, car) = parse_optional(items)?;
    let (rest, cdr) = parse_optional(rest)?;
    expect_empty(rest)?;
    Ok(TypeSpecifier::Cons {
        car: Box::new(car),
        cdr: Box::new(cdr),
    })
}

fn parse_array(items: &[TypeForm], simple: bool) -> Result<TypeSpecifier, TypeError> {
    let (rest, element_type) = parse_optional_element(items)?;
    let dimensions = parse_dimensions(rest)?;
    Ok(TypeSpecifier::Array {
        element_type,
        dimensions,
        simple,
    })
}

fn parse_vector(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let (rest, element_type) = parse_optional_element(items)?;
    let size = if rest.is_empty() {
        None
    } else {
        Some(parse_array_dimension(single(rest)?)?)
    };
    Ok(TypeSpecifier::Vector { element_type, size })
}

fn parse_function(items: &[TypeForm]) -> Result<TypeSpecifier, TypeError> {
    let (lambda_list, rest) = match items.split_first() {
        None => (Vec::new(), items),
        Some((first, rest)) if is_star(first) => (Vec::new(), rest),
        Some((TypeForm::List(list), rest)) => (
            list.iter()
                .map(|item| parse_type_form(item.clone()))
                .collect::<Result<_, _>>()?,
            rest,
        ),
        Some(_) => {
            return Err(TypeError::InvalidForm);
        }
    };
    let (rest, return_type) = parse_optional(rest)?;
    expect_empty(rest)?;
    Ok(TypeSpecifier::Function {
        lambda_list,
        return_type: Box::new(return_type),
    })
}

fn parse_optional(items: &[TypeForm]) -> Result<(&[TypeForm], TypeSpecifier), TypeError> {
    items.split_first().map_or_else(
        || Ok((items, TypeSpecifier::Named(NamedType::T))),
        |(first, rest)| {
            let parsed = if is_star(first) {
                TypeSpecifier::Named(NamedType::T)
            } else {
                parse_type_form(first.clone())?
            };
            Ok((rest, parsed))
        },
    )
}

fn parse_optional_element(
    items: &[TypeForm],
) -> Result<(&[TypeForm], Option<Box<TypeSpecifier>>), TypeError> {
    items.split_first().map_or_else(
        || Ok((items, None)),
        |(first, rest)| {
            let element = if is_star(first) {
                None
            } else {
                Some(Box::new(parse_element_type(first)?))
            };
            Ok((rest, element))
        },
    )
}

/// An element type. `bit`, `(mod 1)` and `(mod 2)` make bit arrays, unlike
/// other spellings of the same integers, so they keep a name of their own.
fn parse_element_type(form: &TypeForm) -> Result<TypeSpecifier, TypeError> {
    let bit = match form {
        TypeForm::Symbol(name) => name == "BIT",
        TypeForm::List(items) => matches!(
            items.as_slice(),
            [TypeForm::Symbol(operator), TypeForm::Value(Value::Integer(1 | 2))]
                if operator == "MOD"
        ),
        TypeForm::Class(_) | TypeForm::Value(_) => false,
    };
    if bit {
        Ok(TypeSpecifier::Named(NamedType::Bit))
    } else {
        parse_type_form(form.clone())
    }
}

fn parse_dimensions(items: &[TypeForm]) -> Result<Option<ArrayDimensions>, TypeError> {
    if items.is_empty() {
        return Ok(None);
    }
    let first = single(items)?;
    if is_star(first) {
        return Ok(Some(ArrayDimensions::Wild));
    }
    if let Some(rank) = as_integer(first) {
        let rank = usize::try_from(rank).map_err(|_| TypeError::InvalidForm)?;
        return Ok(Some(ArrayDimensions::Rank(checked_rank(rank)?)));
    }
    let values: &[TypeForm] = match first {
        TypeForm::List(values) => values,
        TypeForm::Value(Value::Nil) => &[],
        TypeForm::Symbol(_) | TypeForm::Class(_) | TypeForm::Value(_) => {
            return Err(TypeError::InvalidForm);
        }
    };
    checked_rank(values.len())?;
    Ok(Some(ArrayDimensions::Ranks(
        values
            .iter()
            .map(parse_array_dimension)
            .collect::<Result<_, _>>()?,
    )))
}

/// `array-rank-limit`: the type set holds one axis per rank.
const ARRAY_RANK_LIMIT: usize = 8;

fn checked_rank(rank: usize) -> Result<usize, TypeError> {
    if rank < ARRAY_RANK_LIMIT {
        Ok(rank)
    } else {
        Err(TypeError::InvalidForm)
    }
}

fn parse_array_dimension(form: &TypeForm) -> Result<ArrayDimension, TypeError> {
    if is_star(form) {
        return Ok(ArrayDimension::Any);
    }
    let value = as_integer(form).ok_or(TypeError::InvalidForm)?;
    Ok(ArrayDimension::Exact(
        usize::try_from(value).map_err(|_| TypeError::InvalidForm)?,
    ))
}
fn as_single_integer(items: &[TypeForm]) -> Result<i64, TypeError> {
    as_integer(single(items)?).ok_or(TypeError::InvalidForm)
}
fn as_integer(form: &TypeForm) -> Option<i64> {
    match form {
        TypeForm::Value(Value::Integer(value)) => Some(*value),
        TypeForm::Class(_) | TypeForm::Symbol(_) | TypeForm::List(_) | TypeForm::Value(_) => None,
    }
}
fn as_value(form: &TypeForm) -> Result<Value, TypeError> {
    match form {
        TypeForm::Value(value) => Ok(value.clone()),
        TypeForm::Class(_) | TypeForm::Symbol(_) | TypeForm::List(_) => Err(TypeError::InvalidForm),
    }
}
fn is_star(form: &TypeForm) -> bool {
    matches!(form, TypeForm::Symbol(name) if name == "*")
}
fn single(items: &[TypeForm]) -> Result<&TypeForm, TypeError> {
    items
        .first()
        .filter(|_| items.len() == 1)
        .ok_or(TypeError::InvalidForm)
}
fn expect_empty(items: &[TypeForm]) -> Result<(), TypeError> {
    if items.is_empty() {
        Ok(())
    } else {
        Err(TypeError::InvalidForm)
    }
}

#[cfg(test)]
mod tests {
    use super::{TypeForm, parse_type_form};
    use crate::{IntegerBound, TypeError, TypeSpecifier, Value};

    #[test]
    fn parses_integer_range() {
        let form = TypeForm::List(vec![
            TypeForm::Symbol("INTEGER".into()),
            TypeForm::Value(Value::Integer(1)),
            TypeForm::Symbol("*".into()),
        ]);
        assert_eq!(
            parse_type_form(form),
            Ok(TypeSpecifier::IntegerRange {
                low: IntegerBound::Inclusive(1),
                high: IntegerBound::Unbounded
            })
        );
    }

    #[test]
    fn rejects_non_type_value() {
        assert_eq!(
            parse_type_form(TypeForm::Value(Value::Integer(1))),
            Err(TypeError::InvalidForm)
        );
    }
}
