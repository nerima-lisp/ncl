//! Result type specifiers accepted by MAP and CONCATENATE.

use super::Representation;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, HeapRootedWord, LispError, Local, ObjectError, Package, Runtime, Scope,
    ThreadContext, Word, with_roots,
};
use ncl_types::NamedType;

/// An inclusive range of sequence lengths without an upper bound when
/// `maximum` is `None`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct LengthRange {
    minimum: usize,
    maximum: Option<usize>,
}

impl LengthRange {
    const ANY: Self = Self {
        minimum: 0,
        maximum: None,
    };

    const fn exactly(length: usize) -> Self {
        Self {
            minimum: length,
            maximum: Some(length),
        }
    }

    fn contains(self, length: usize) -> bool {
        self.minimum <= length && self.maximum.is_none_or(|maximum| length <= maximum)
    }

    /// The lengths of a list whose tail has a length in this range.
    fn after_cons(self) -> Self {
        Self {
            minimum: self.minimum.saturating_add(1),
            maximum: self.maximum.map(|maximum| maximum.saturating_add(1)),
        }
    }

    fn intersection(self, other: Self) -> Option<Self> {
        let minimum = self.minimum.max(other.minimum);
        let maximum = match (self.maximum, other.maximum) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (left, right) => left.or(right),
        };
        maximum
            .is_none_or(|maximum| minimum <= maximum)
            .then_some(Self { minimum, maximum })
    }
}

/// The sequence representation and lengths named by a result type specifier.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResultType {
    representation: Representation,
    lengths: Vec<LengthRange>,
}

impl ResultType {
    /// Resolve a type specifier after expanding its `deftype` names.
    ///
    /// # Errors
    /// Signals a type error when the specifier does not name a list or a
    /// rank-one array type.
    pub fn resolve(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        specifier: Word,
    ) -> Result<Self, ObjectError> {
        let mut scope = Scope::new(ctx);
        let expanded =
            ncl_types::expand_deftype_specifier(scope.context_mut(), runtime, specifier)?;
        let expanded = scope.root::<Word>(Local::from_word(expanded));
        let specifier = scope.get(expanded).as_word();
        let checked = check_integers(scope.context_mut(), runtime, specifier);
        let specifier = scope.get(expanded).as_word();
        match checked.and_then(|()| parse(scope.context_mut(), runtime, specifier)) {
            Ok(Some(result)) => return Ok(result),
            Ok(None) | Err(ObjectError::TypeError) => {}
            Err(error) => return Err(error),
        }
        let specifier = scope.get(expanded).as_word();
        let datum = if specifier.is_cons() {
            ncl_object::car(scope.context(), specifier)?
        } else {
            specifier
        };
        type_error(scope.context_mut(), runtime, datum, "SEQUENCE")
    }

    /// Build the result sequence from its elements.
    ///
    /// # Errors
    /// Signals a type error when the number of elements or an element does not
    /// fit the result type.
    pub fn build(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        values: &[Word],
    ) -> Result<Word, ObjectError> {
        let fits = self
            .lengths
            .iter()
            .any(|length| length.contains(values.len()));
        match self.representation {
            Representation::List if fits => super::list_from(ctx, runtime, values),
            Representation::Vector(element_type) if fits => {
                super::vector_from(ctx, runtime, element_type, values)
            }
            Representation::List if values.is_empty() => {
                type_error(ctx, runtime, Word::NIL, "CONS")
            }
            Representation::List if self.lengths == [LengthRange::exactly(0)] => {
                let list = super::list_from(ctx, runtime, values)?;
                type_error(ctx, runtime, list, "NULL")
            }
            Representation::List | Representation::Vector(_) => {
                length_error(ctx, runtime, values.len(), &self.lengths)
            }
        }
    }

    fn list(length: LengthRange) -> Self {
        Self {
            representation: Representation::List,
            lengths: vec![length],
        }
    }

    fn vector(element_type: ArrayElementType, length: LengthRange) -> Self {
        Self {
            representation: Representation::Vector(element_type),
            lengths: vec![length],
        }
    }

    fn intersection(self, other: &Self) -> Option<Self> {
        let representation = self.representation.intersection(other.representation)?;
        let mut lengths = self
            .lengths
            .iter()
            .flat_map(|left| {
                other
                    .lengths
                    .iter()
                    .filter_map(move |right| left.intersection(*right))
            })
            .collect::<Vec<_>>();
        lengths.sort_unstable();
        lengths.dedup();
        (!lengths.is_empty()).then_some(Self {
            representation,
            lengths,
        })
    }
}

fn length_word(length: usize) -> Result<Word, ObjectError> {
    i64::try_from(length)
        .map(Word::fixnum)
        .map_err(|_| ObjectError::Layout)
}

fn type_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

/// Build a type error whose expected type is the standard type `name`.
///
/// # Errors
/// Returns an object error when the type name cannot be interned.
pub fn named_type_error(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    name: &str,
) -> Result<LispError, ObjectError> {
    let datum = HeapRootedWord::new(ctx, datum)?;
    let expected_type = type_symbol(ctx, runtime, name)?;
    Ok(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }))
}

/// Signal a type error whose expected type is the standard type `name`.
pub fn type_error<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    datum: Word,
    name: &str,
) -> Result<T, ObjectError> {
    let error = named_type_error(ctx, runtime, datum, name)?;
    ctx.set_pending_lisp_error(error);
    Err(ObjectError::TypeError)
}

/// Signal a type error whose datum is the length and whose expected type is
/// the union of the accepted ranges.
fn length_error<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    length: usize,
    accepted: &[LengthRange],
) -> Result<T, ObjectError> {
    let mut scope = Scope::new(ctx);
    let mut ranges = Vec::with_capacity(accepted.len());
    for range in accepted {
        let bounds = [Some(range.minimum), range.maximum]
            .into_iter()
            .flatten()
            .map(length_word)
            .collect::<Result<Vec<_>, _>>()?;
        let mut form = vec![type_symbol(scope.context_mut(), runtime, "INTEGER")?];
        form.extend(bounds);
        ranges.push(super::list_from_scope(&mut scope, runtime, &form)?);
    }
    let expected_type = if let [range] = ranges.as_slice() {
        scope.get(*range).as_word()
    } else {
        let mut form = vec![type_symbol(scope.context_mut(), runtime, "OR")?];
        form.extend(ranges.iter().map(|range| scope.get(*range).as_word()));
        super::list_from(scope.context_mut(), runtime, &form)?
    };
    let datum = length_word(length)?;
    scope
        .context_mut()
        .set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
            datum,
            expected_type,
        }));
    Err(ObjectError::TypeError)
}

/// Split a type specifier into its name and operands.
fn type_form(
    ctx: &ThreadContext,
    specifier: Word,
) -> Result<Option<(String, Vec<Word>)>, ObjectError> {
    if !specifier.is_cons() {
        return Ok(super::symbol_text(ctx, specifier)?.map(|name| (name, Vec::new())));
    }
    let Some(name) = super::symbol_text(ctx, ncl_object::car(ctx, specifier)?)? else {
        return Ok(None);
    };
    let operands = super::sequence_value(ctx, ncl_object::cdr(ctx, specifier)?)
        .and_then(|operands| super::selection::sequence_values(ctx, operands))?;
    Ok(Some((name, operands)))
}

/// Reject a malformed integer type wherever `specifier` names a type.
fn check_integers(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<(), ObjectError> {
    if !specifier.is_cons() {
        return Ok(());
    }
    let Some((name, operands)) = type_form(ctx, specifier)? else {
        return Ok(());
    };
    let types = match name.as_str() {
        "OR" | "AND" | "NOT" | "CONS" | "COMPLEX" => operands.as_slice(),
        "VECTOR" | "ARRAY" | "SIMPLE-ARRAY" => operands.get(..1).unwrap_or_default(),
        "INTEGER" | "UNSIGNED-BYTE" | "SIGNED-BYTE" | "MOD"
            if !operands.is_empty()
                && super::integer_element_type(ctx, &name, &operands)?.is_none()
                && upgraded_element(ctx, runtime, specifier)?.is_none() =>
        {
            return Err(ObjectError::TypeError);
        }
        _ => &[], // check-added-lines: allow(wildcard) the other types nest no element type
    };
    with_roots(ctx, types, |ctx, types| {
        types
            .iter()
            .try_for_each(|part| check_integers(ctx, runtime, part.get()))
    })
}

/// Read a sequence type, or return `None` for a type that names no single
/// sequence representation. A malformed sequence type is a type error.
fn parse(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Option<ResultType>, ObjectError> {
    let Some((name, operands)) = type_form(ctx, specifier)? else {
        return Ok(None);
    };
    match (name.as_str(), operands.as_slice()) {
        ("LIST", []) => Ok(Some(ResultType::list(LengthRange::ANY))),
        ("NULL", []) => Ok(Some(ResultType::list(LengthRange::exactly(0)))),
        ("EQL" | "MEMBER", [value]) if *value == Word::NIL => {
            Ok(Some(ResultType::list(LengthRange::exactly(0))))
        }
        ("CONS", [] | [_]) => Ok(Some(ResultType::list(LengthRange::ANY.after_cons()))),
        ("CONS", [_, tail]) => cons_type(ctx, runtime, *tail).map(Some),
        ("OR", alternatives) => union_type(ctx, runtime, alternatives),
        ("AND", constraints) => intersection_type(ctx, runtime, constraints),
        ("NOT", [excluded]) => parse(ctx, runtime, *excluded).map(|_| None),
        ("SIMPLE-VECTOR", size) => sized_vector(ctx, ArrayElementType::T, size),
        ("STRING" | "SIMPLE-STRING" | "BASE-STRING" | "SIMPLE-BASE-STRING", size) => {
            sized_vector(ctx, ArrayElementType::Character, size)
        }
        ("BIT-VECTOR" | "SIMPLE-BIT-VECTOR", size) => {
            sized_vector(ctx, ArrayElementType::Bit, size)
        }
        ("VECTOR", []) => sized_vector(ctx, ArrayElementType::T, &[]),
        ("VECTOR", [element, size @ ..]) => element_vector(ctx, runtime, *element, size),
        ("ARRAY" | "SIMPLE-ARRAY", [element, rank]) if rank.as_fixnum() == Some(1) => {
            element_vector(ctx, runtime, *element, &[])
        }
        ("ARRAY" | "SIMPLE-ARRAY", [element, dimensions]) if dimensions.is_cons() => {
            let dimensions = super::sequence_value(ctx, *dimensions)
                .and_then(|dimensions| super::selection::sequence_values(ctx, dimensions))?;
            if let [_] = dimensions.as_slice() {
                return element_vector(ctx, runtime, *element, &dimensions);
            }
            for dimension in dimensions {
                vector_length(ctx, &[dimension])?.ok_or(ObjectError::TypeError)?;
            }
            Ok(None)
        }
        ("ARRAY" | "SIMPLE-ARRAY", [_, rank]) if *rank != Word::NIL => {
            let rank = vector_length(ctx, &[*rank])?;
            rank.map(|_| None).ok_or(ObjectError::TypeError)
        }
        ("LIST" | "NULL", [_, ..]) | ("CONS" | "ARRAY" | "SIMPLE-ARRAY", [_, _, _, ..]) => {
            Err(ObjectError::TypeError)
        }
        _ => Ok(None), // check-added-lines: allow(wildcard) every other type is not a sequence type
    }
}

/// A cons type constrains the length only when its tail is a list type.
fn cons_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    tail: Word,
) -> Result<ResultType, ObjectError> {
    let lengths = parse(ctx, runtime, tail)?
        .filter(|tail| tail.representation == Representation::List)
        .map_or_else(|| vec![LengthRange::ANY], |tail| tail.lengths);
    Ok(ResultType {
        representation: Representation::List,
        lengths: lengths.into_iter().map(LengthRange::after_cons).collect(),
    })
}

/// Every alternative must name the same representation.
fn union_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    alternatives: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    with_roots(ctx, alternatives, |ctx, alternatives| {
        let mut union: Option<ResultType> = None;
        let mut mixed = false;
        for alternative in alternatives {
            match (parse(ctx, runtime, alternative.get())?, &mut union) {
                (Some(parsed), Some(known)) if known.representation == parsed.representation => {
                    known.lengths.extend(parsed.lengths);
                }
                (Some(parsed), None) => union = Some(parsed),
                (_, _) => mixed = true,
            }
        }
        Ok(union.filter(|_| !mixed))
    })
}

/// A constraint that names no sequence type narrows neither the
/// representation nor the length.
fn intersection_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    constraints: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    with_roots(ctx, constraints, |ctx, constraints| {
        let mut intersection: Option<ResultType> = None;
        let mut disjoint = false;
        for constraint in constraints {
            let Some(parsed) = parse(ctx, runtime, constraint.get())? else {
                continue;
            };
            let narrowed = match intersection {
                Some(known) => known.intersection(&parsed),
                None => Some(parsed),
            };
            disjoint |= narrowed.is_none();
            intersection = narrowed;
        }
        Ok(intersection.filter(|_| !disjoint))
    })
}

fn element_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element: Word,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    let element_type = element_type(ctx, runtime, element)?.ok_or(ObjectError::TypeError)?;
    sized_vector(ctx, element_type, size)
}

fn sized_vector(
    ctx: &ThreadContext,
    element_type: ArrayElementType,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    let length = vector_length(ctx, size)?.ok_or(ObjectError::TypeError)?;
    Ok(Some(ResultType::vector(element_type, length)))
}

/// Read an optional size operand, or return `None` when it is invalid.
fn vector_length(ctx: &ThreadContext, size: &[Word]) -> Result<Option<LengthRange>, ObjectError> {
    Ok(match size {
        [] => Some(LengthRange::ANY),
        [size] => match size.as_fixnum() {
            Some(size) => usize::try_from(size).ok().map(LengthRange::exactly),
            None => (super::symbol_text(ctx, *size)?.as_deref() == Some("*"))
                .then_some(LengthRange::ANY),
        },
        _ => None, // check-added-lines: allow(wildcard) vector types take at most one size
    })
}

/// The upgraded type of a specifier that the type model can represent.
fn upgraded_element(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Option<ArrayElementType>, ObjectError> {
    match ncl_types::parse_type_specifier_with_runtime(ctx, runtime, specifier) {
        Ok(specifier) => {
            Ok(ncl_types::upgraded_element(&specifier).map(ncl_types::Element::array_element_type))
        }
        Err(ncl_types::TypeError::Object(error @ ObjectError::Storage(_))) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Upgrade an element type specifier, or return `None` when it names no type.
fn element_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Option<ArrayElementType>, ObjectError> {
    if specifier == Word::NIL {
        return Ok(Some(ArrayElementType::Nil));
    }
    if specifier == Word::TRUE {
        return Ok(Some(ArrayElementType::T));
    }
    let Some((name, operands)) = type_form(ctx, specifier)? else {
        return upgraded_element(ctx, runtime, specifier);
    };
    if operands.is_empty()
        && matches!(
            name.as_str(),
            "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR"
        )
    {
        return Ok(Some(ArrayElementType::Character));
    }
    let integers = super::integer_element_type(ctx, &name, &operands)?;
    Ok(match upgraded_element(ctx, runtime, specifier)? {
        // The type model holds one set of floats, so the name tells them apart.
        Some(ArrayElementType::SingleFloat)
            if matches!(name.as_str(), "DOUBLE-FLOAT" | "LONG-FLOAT") =>
        {
            Some(ArrayElementType::DoubleFloat)
        }
        Some(element) => Some(element),
        None if integers.is_some() => integers,
        None => (matches!(name.as_str(), "*" | "OR" | "AND" | "NOT" | "SATISFIES")
            || NamedType::from_name(&name).is_some()
            || runtime.class(ctx, &name).is_some())
        .then_some(ArrayElementType::T),
    })
}

#[cfg(test)]
#[path = "../../tests/support/result_type_internal.rs"]
mod tests;
