//! Result type specifiers accepted by MAP and CONCATENATE.

use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    ArrayElementType, HeapRootedWord, LispError, Local, ObjectError, ObjectRef, Package, Runtime,
    Scope, ThreadContext, Word, classify_object, string_length, string_ref, symbol_name,
    with_roots,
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
        if let Some(result) = parse(scope.context_mut(), runtime, specifier)? {
            return Ok(result);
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

fn symbol_text(ctx: &ThreadContext, word: Word) -> Result<Option<String>, ObjectError> {
    let ObjectRef::Symbol(symbol) = classify_object(ctx, word) else {
        return Ok(None);
    };
    let name = symbol_name(ctx, symbol)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect::<Result<String, _>>()
        .map(Some)
}

/// Split a type specifier into its name and operands.
fn type_form(
    ctx: &ThreadContext,
    specifier: Word,
) -> Result<Option<(String, Vec<Word>)>, ObjectError> {
    if !specifier.is_cons() {
        return Ok(symbol_text(ctx, specifier)?.map(|name| (name, Vec::new())));
    }
    let Some(name) = symbol_text(ctx, ncl_object::car(ctx, specifier)?)? else {
        return Ok(None);
    };
    let operands = super::sequence_value(ctx, ncl_object::cdr(ctx, specifier)?)
        .and_then(|operands| super::selection::sequence_values(ctx, operands))?;
    Ok(Some((name, operands)))
}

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
        ("SIMPLE-VECTOR", size) => sized_vector(ctx, ArrayElementType::T, size),
        ("STRING" | "SIMPLE-STRING" | "BASE-STRING" | "SIMPLE-BASE-STRING", size) => {
            sized_vector(ctx, ArrayElementType::Character, size)
        }
        ("BIT-VECTOR" | "SIMPLE-BIT-VECTOR", size) => {
            sized_vector(ctx, ArrayElementType::Bit, size)
        }
        ("VECTOR", []) => sized_vector(ctx, ArrayElementType::T, &[]),
        ("VECTOR", [element, size @ ..]) => element_vector(ctx, runtime, *element, size),
        ("ARRAY" | "SIMPLE-ARRAY", [element, dimensions]) => {
            if dimensions.as_fixnum() == Some(1) {
                return element_vector(ctx, runtime, *element, &[]);
            }
            if !dimensions.is_cons() {
                return Ok(None);
            }
            let dimensions = super::sequence_value(ctx, *dimensions)
                .and_then(|dimensions| super::selection::sequence_values(ctx, dimensions))?;
            match dimensions.as_slice() {
                [_] => element_vector(ctx, runtime, *element, &dimensions),
                _ => Ok(None), // check-added-lines: allow(wildcard) sequences are rank-one arrays
            }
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
        for alternative in alternatives {
            let Some(parsed) = parse(ctx, runtime, alternative.get())? else {
                return Ok(None);
            };
            if let Some(known) = &mut union {
                if known.representation != parsed.representation {
                    return Ok(None);
                }
                known.lengths.extend(parsed.lengths);
            } else {
                union = Some(parsed);
            }
        }
        Ok(union)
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
        for constraint in constraints {
            let Some(parsed) = parse(ctx, runtime, constraint.get())? else {
                continue;
            };
            intersection = match intersection {
                Some(known) => {
                    let Some(narrowed) = known.intersection(&parsed) else {
                        return Ok(None);
                    };
                    Some(narrowed)
                }
                None => Some(parsed),
            };
        }
        Ok(intersection)
    })
}

fn element_vector(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    element: Word,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    let Some(length) = vector_length(ctx, size)? else {
        return Ok(None);
    };
    Ok(element_type(ctx, runtime, element)?
        .map(|element_type| ResultType::vector(element_type, length)))
}

fn sized_vector(
    ctx: &ThreadContext,
    element_type: ArrayElementType,
    size: &[Word],
) -> Result<Option<ResultType>, ObjectError> {
    Ok(vector_length(ctx, size)?.map(|length| ResultType::vector(element_type, length)))
}

/// Read an optional size operand, or return `None` when it is invalid.
fn vector_length(ctx: &ThreadContext, size: &[Word]) -> Result<Option<LengthRange>, ObjectError> {
    Ok(match size {
        [] => Some(LengthRange::ANY),
        [size] => match size.as_fixnum() {
            Some(size) => usize::try_from(size).ok().map(LengthRange::exactly),
            None => (symbol_text(ctx, *size)?.as_deref() == Some("*")).then_some(LengthRange::ANY),
        },
        _ => None, // check-added-lines: allow(wildcard) vector types take at most one size
    })
}

/// The upgraded type of a specifier that the type model can represent.
fn upgraded_element(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Option<ArrayElementType> {
    let specifier = ncl_types::parse_type_specifier_with_runtime(ctx, runtime, specifier).ok()?;
    ncl_types::upgraded_element(&specifier).map(ncl_types::Element::array_element_type)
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
        return Ok(None);
    };
    let first = operands.first().and_then(|operand| operand.as_fixnum());
    Ok(match name.as_str() {
        "BIT" => Some(ArrayElementType::Bit),
        "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR" => {
            Some(ArrayElementType::Character)
        }
        "INTEGER" | "OR" | "AND" | "MEMBER" | "EQL"
            if let Some(element) = upgraded_element(ctx, runtime, specifier) =>
        {
            Some(element)
        }
        "MOD" if matches!(first, Some(1 | 2)) => Some(ArrayElementType::Bit),
        "UNSIGNED-BYTE" if first == Some(1) => Some(ArrayElementType::Bit),
        "UNSIGNED-BYTE" | "MOD" => Some(ArrayElementType::Unsigned),
        "INTEGER" if first.is_some_and(|low| low >= 0) => Some(ArrayElementType::Unsigned),
        "INTEGER" | "SIGNED-BYTE" | "FIXNUM" => Some(ArrayElementType::Signed),
        "FLOAT" | "SHORT-FLOAT" | "SINGLE-FLOAT" => Some(ArrayElementType::SingleFloat),
        "DOUBLE-FLOAT" | "LONG-FLOAT" => Some(ArrayElementType::DoubleFloat),
        "*" | "OR" | "AND" | "NOT" | "MEMBER" | "EQL" | "SATISFIES" => Some(ArrayElementType::T),
        name => (NamedType::from_name(name).is_some() || runtime.class(ctx, name).is_some())
            .then_some(ArrayElementType::T),
    })
}

#[cfg(test)]
#[path = "../../tests/support/result_type_internal.rs"]
mod tests;
