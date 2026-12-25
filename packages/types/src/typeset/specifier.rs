//! The set each type specifier describes.

use super::shapes::{Shapes, axis, axis_full, shapes};
use super::{
    Atoms, CHAR_MAX, ELEMENTS, Element, FIXNUM_MAX, FIXNUM_MIN, Leaf, TypeSet, character_range,
};
use crate::interval::{Bound, Domain, Intervals, Num, Openness};
use crate::{IntegerBound, NamedType, NumberKind, ObjectKind, RealBound, TypeSpecifier, Value};

fn integers(low: Bound, high: Bound) -> TypeSet {
    let mut set = TypeSet::empty();
    set.integers = Intervals::range(Domain::Discrete, low, high);
    set
}

fn reals(kind: NumberKind, low: Bound, high: Bound) -> TypeSet {
    let mut set = TypeSet::empty();
    if kind != NumberKind::Float {
        set.integers = Intervals::range(Domain::Discrete, low, high);
        set.ratios = Intervals::range(Domain::Ratio, low, high);
    }
    if kind != NumberKind::Rational {
        set.floats = Intervals::range(Domain::Dense, low, high);
        // A range is numeric, so one that holds zero holds both signed zeros.
        let zero = Some((Num::Float(0.0), Openness::Closed));
        let zero = Intervals::range(Domain::Dense, zero, zero);
        if !set.floats.intersect(&zero).is_empty() {
            set.set_atoms(Leaf::NegativeZero, Atoms::all());
        }
    }
    set
}

fn characters(ranges: &[(i128, i128)]) -> TypeSet {
    let mut set = TypeSet::empty();
    for &(low, high) in ranges {
        set.characters = set.characters.union(&character_range(low, high));
    }
    set
}

fn vectors(elements: &[Element], simple_only: bool) -> TypeSet {
    let shapes = Shapes::of_rank(1, vec![axis_full()]);
    TypeSet::arrays_of(elements, simple_only, &shapes)
}

fn named_set(named: NamedType) -> TypeSet {
    use Leaf::{Function, Keyword, Null, Symbol, True};
    let fixnum = (
        Some((Num::Int(FIXNUM_MIN), Openness::Closed)),
        Some((Num::Int(FIXNUM_MAX), Openness::Closed)),
    );
    match named {
        NamedType::T | NamedType::ValuesType => TypeSet::universe(),
        NamedType::Nil | NamedType::ExtendedChar => TypeSet::empty(),
        NamedType::Boolean => TypeSet::leaf(&[Null, True]),
        NamedType::Symbol => TypeSet::leaf(&[Null, True, Keyword, Symbol]),
        NamedType::Keyword => TypeSet::leaf(&[Keyword]),
        NamedType::Package => TypeSet::leaf(&[Leaf::Package]),
        // Every function is compiled before it can run.
        NamedType::Function | NamedType::CompiledFunction => TypeSet::leaf(&[Function]),
        NamedType::Cons => TypeSet::cons(None, None),
        NamedType::List => named_set(NamedType::Cons).union(&TypeSet::leaf(&[Null])),
        NamedType::Null => TypeSet::leaf(&[Null]),
        NamedType::Atom => named_set(NamedType::Cons).complement(),
        NamedType::Number => {
            reals(NumberKind::Real, None, None).union(&named_set(NamedType::Complex))
        }
        NamedType::Real => reals(NumberKind::Real, None, None),
        NamedType::Rational => reals(NumberKind::Rational, None, None),
        NamedType::Integer => integers(None, None),
        NamedType::Fixnum => integers(fixnum.0, fixnum.1),
        NamedType::Bignum => {
            integers(None, None).intersect(&integers(fixnum.0, fixnum.1).complement())
        }
        NamedType::Ratio => {
            let mut set = TypeSet::empty();
            set.ratios = Intervals::full(Domain::Ratio);
            set
        }
        // There is one float representation, so all four formats name it.
        NamedType::Float
        | NamedType::ShortFloat
        | NamedType::SingleFloat
        | NamedType::DoubleFloat
        | NamedType::LongFloat => reals(NumberKind::Float, None, None),
        NamedType::Complex => TypeSet::leaf(&[Leaf::ComplexRational, Leaf::ComplexFloat]),
        NamedType::Character | NamedType::BaseChar => characters(&[(0, CHAR_MAX)]),
        NamedType::StandardChar => characters(&[(10, 10), (32, 126)]),
        NamedType::Bit => integers(
            Some((Num::Int(0), Openness::Closed)),
            Some((Num::Int(1), Openness::Closed)),
        ),
        // CLHS STRING: the vectors whose element type is a subtype of
        // `character`, which `nil` is too.
        NamedType::String => vectors(&[Element::Character, Element::Nil], false),
        NamedType::SimpleString => vectors(&[Element::Character, Element::Nil], true),
        NamedType::BaseString => vectors(&[Element::Character], false),
        NamedType::SimpleBaseString => vectors(&[Element::Character], true),
        NamedType::BitVector => vectors(&[Element::Bit], false),
        NamedType::SimpleBitVector => vectors(&[Element::Bit], true),
        NamedType::Vector => vectors(&ELEMENTS, false),
        NamedType::SimpleVector => vectors(&[Element::T], true),
        NamedType::Array => TypeSet::arrays_of(&ELEMENTS, false, &Shapes::all()),
        NamedType::SimpleArray => TypeSet::arrays_of(&ELEMENTS, true, &Shapes::all()),
        NamedType::Sequence => named_set(NamedType::List).union(&vectors(&ELEMENTS, false)),
        NamedType::HashTable => TypeSet::leaf(&[Leaf::HashTable]),
        NamedType::Stream => TypeSet::leaf(&[Leaf::Stream]),
        NamedType::RandomState => TypeSet::leaf(&[Leaf::RandomState]),
        NamedType::Restart => TypeSet::leaf(&[Leaf::Restart]),
        NamedType::Structure => TypeSet::leaf(&[Leaf::Structure]),
    }
}

/// What is known about a type: the objects it certainly contains, and those it
/// may contain. The two are equal when the type is fully understood.
#[derive(Clone)]
pub struct Bounds {
    pub lower: TypeSet,
    pub upper: TypeSet,
}

impl Bounds {
    fn exact(set: TypeSet) -> Self {
        Self {
            lower: set.clone(),
            upper: set,
        }
    }

    fn unknown() -> Self {
        Self {
            lower: TypeSet::empty(),
            upper: TypeSet::universe(),
        }
    }

    fn or(&self, other: &Self) -> Self {
        Self {
            lower: self.lower.union(&other.lower),
            upper: self.upper.union(&other.upper),
        }
    }

    fn and(&self, other: &Self) -> Self {
        Self {
            lower: self.lower.intersect(&other.lower),
            upper: self.upper.intersect(&other.upper),
        }
    }

    fn not(&self) -> Self {
        Self {
            lower: self.upper.complement(),
            upper: self.lower.complement(),
        }
    }
}

/// Describe a type specifier as a set of objects.
pub fn bounds(spec: &TypeSpecifier) -> Bounds {
    match spec {
        TypeSpecifier::Named(named) => Bounds::exact(named_set(*named)),
        TypeSpecifier::IntegerRange { low, high } => {
            Bounds::exact(integers(integer_bound(*low), integer_bound(*high)))
        }
        TypeSpecifier::NumberRange { kind, low, high } => match (real_bound(low), real_bound(high))
        {
            (Some(low), Some(high)) => Bounds::exact(reals(*kind, low, high)),
            _ => Bounds::unknown(), // check-added-lines: allow(wildcard) either endpoint cannot be ordered
        },
        TypeSpecifier::Complex(part) => complex_bounds(part),
        TypeSpecifier::Or(specs) => specs
            .iter()
            .fold(Bounds::exact(TypeSet::empty()), |all, spec| {
                all.or(&bounds(spec))
            }),
        TypeSpecifier::And(specs) => specs
            .iter()
            .fold(Bounds::exact(TypeSet::universe()), |all, spec| {
                all.and(&bounds(spec))
            }),
        TypeSpecifier::Not(inner) => bounds(inner).not(),
        TypeSpecifier::Member(values) => values
            .iter()
            .fold(Bounds::exact(TypeSet::empty()), |all, value| {
                all.or(&value_bounds(value))
            }),
        TypeSpecifier::Eql(value) => value_bounds(value),
        TypeSpecifier::Cons { car, cdr } => {
            let car = bounds(car);
            let cdr = bounds(cdr);
            Bounds {
                lower: TypeSet::cons(Some(Box::new(car.lower)), Some(Box::new(cdr.lower))),
                upper: TypeSet::cons(Some(Box::new(car.upper)), Some(Box::new(cdr.upper))),
            }
        }
        TypeSpecifier::Array {
            element_type,
            dimensions,
            simple,
        } => array_bounds(
            element_type.as_deref(),
            &shapes(dimensions.as_ref()),
            *simple,
        ),
        TypeSpecifier::Vector { element_type, size } => {
            let axis = size.map_or_else(axis_full, axis);
            array_bounds(
                element_type.as_deref(),
                &Shapes::of_rank(1, vec![axis]),
                false,
            )
        }
        TypeSpecifier::Function {
            lambda_list,
            return_type,
        } => {
            let functions = named_set(NamedType::Function);
            if lambda_list.is_empty() && **return_type == TypeSpecifier::Named(NamedType::T) {
                Bounds::exact(functions)
            } else {
                Bounds {
                    lower: TypeSet::empty(),
                    upper: functions,
                }
            }
        }
        TypeSpecifier::Class(_)
        | TypeSpecifier::Satisfies(_)
        | TypeSpecifier::Deftype { .. }
        | TypeSpecifier::Values(_) => Bounds::unknown(),
    }
}

/// Complex numbers whose parts have the upgraded type of `part`: rational,
/// float, or either.
fn complex_bounds(part: &TypeSpecifier) -> Bounds {
    let both = named_set(NamedType::Complex);
    let Bounds { lower, upper } = bounds(part);
    if !upper.is_subset(&lower) || !upper.is_subset(&named_set(NamedType::Real)) {
        return Bounds {
            lower: TypeSet::empty(),
            upper: both,
        };
    }
    Bounds::exact(if upper.is_empty() {
        TypeSet::empty()
    } else if upper.is_subset(&named_set(NamedType::Rational)) {
        TypeSet::leaf(&[Leaf::ComplexRational])
    } else if upper.is_subset(&named_set(NamedType::Float)) {
        TypeSet::leaf(&[Leaf::ComplexFloat])
    } else {
        both
    })
}

fn array_bounds(element_type: Option<&TypeSpecifier>, shapes: &Shapes, simple: bool) -> Bounds {
    let Some(element_type) = element_type else {
        return Bounds::exact(TypeSet::arrays_of(&ELEMENTS, simple, shapes));
    };
    match upgraded_element(element_type) {
        Some(element) => Bounds::exact(TypeSet::arrays_of(&[element], simple, shapes)),
        None => Bounds {
            lower: TypeSet::empty(),
            upper: TypeSet::arrays_of(&ELEMENTS, simple, shapes),
        },
    }
}

/// The element type `make-array` gives an array declared with `spec`, or
/// `None` when an unexpanded name leaves it open. The array builtins choose by
/// the spelling of the specifier rather than by the objects it describes.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Every other specifier makes a general array."
)]
pub fn upgraded_element(spec: &TypeSpecifier) -> Option<Element> {
    Some(match spec {
        TypeSpecifier::Named(named) => match named {
            NamedType::Bit => Element::Bit,
            NamedType::Character | NamedType::BaseChar => Element::Character,
            NamedType::Fixnum => Element::Fixnum,
            NamedType::Integer => Element::Signed,
            NamedType::Float
            | NamedType::ShortFloat
            | NamedType::SingleFloat
            | NamedType::DoubleFloat
            | NamedType::LongFloat => Element::Float,
            NamedType::Nil => Element::Nil,
            _ => Element::T, // check-added-lines: allow(wildcard) other names upgrade to T
        },
        TypeSpecifier::IntegerRange { low, .. } => match low {
            IntegerBound::Inclusive(low) | IntegerBound::Exclusive(low) if *low >= 0 => {
                Element::Unsigned
            }
            IntegerBound::Unbounded | IntegerBound::Inclusive(_) | IntegerBound::Exclusive(_) => {
                Element::Signed
            }
        },
        _ if names_unexpanded(spec) => return None,
        TypeSpecifier::Member(_)
        | TypeSpecifier::Eql(_)
        | TypeSpecifier::Or(_)
        | TypeSpecifier::And(_) => narrow_element(spec),
        _ => Element::T, // check-added-lines: allow(wildcard) compound specifiers make general arrays
    })
}

/// CLHS 15.1.2.1: a subtype of `bit` or of `character` upgrades as that type
/// does. The empty type is a subtype of both and stays general.
fn narrow_element(spec: &TypeSpecifier) -> Element {
    let set = bounds(spec).upper;
    let within = |named| set.is_subset(&bounds(&TypeSpecifier::Named(named)).lower);
    if within(NamedType::Nil) {
        Element::T
    } else if within(NamedType::Bit) {
        Element::Bit
    } else if within(NamedType::Character) {
        Element::Character
    } else {
        Element::T
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Only compound specifiers nest others."
)]
fn names_unexpanded(spec: &TypeSpecifier) -> bool {
    match spec {
        TypeSpecifier::Deftype { .. } => true,
        TypeSpecifier::Or(specs) | TypeSpecifier::And(specs) | TypeSpecifier::Values(specs) => {
            specs.iter().any(names_unexpanded)
        }
        TypeSpecifier::Not(inner) => names_unexpanded(inner),
        TypeSpecifier::Array { element_type, .. } | TypeSpecifier::Vector { element_type, .. } => {
            element_type.as_deref().is_some_and(names_unexpanded)
        }
        TypeSpecifier::Cons { car, cdr } => names_unexpanded(car) || names_unexpanded(cdr),
        _ => false, // check-added-lines: allow(wildcard) the other forms nest no specifier
    }
}

fn value_bounds(value: &Value) -> Bounds {
    let atom = |leaf: Leaf| {
        let mut set = TypeSet::empty();
        set.set_atoms(
            leaf,
            Atoms {
                negated: false,
                values: vec![value.clone()],
            },
        );
        set
    };
    let point = |num: Num| Some((num, Openness::Closed));
    Bounds::exact(match value {
        Value::Nil => TypeSet::leaf(&[Leaf::Null]),
        Value::True => TypeSet::leaf(&[Leaf::True]),
        Value::Integer(int) => {
            let end = point(Num::Int(i128::from(*int)));
            integers(end, end)
        }
        Value::Float(bits) if *bits == (-0.0_f64).to_bits() => TypeSet::leaf(&[Leaf::NegativeZero]),
        Value::Float(bits) => {
            let end = point(Num::Float(f64::from_bits(*bits)));
            let mut set = TypeSet::empty();
            set.floats = Intervals::range(Domain::Dense, end, end);
            set
        }
        Value::Ratio {
            numerator,
            denominator,
        } => match Num::ratio(*numerator, *denominator) {
            Some(num) => reals(NumberKind::Rational, point(num), point(num)),
            None => return Bounds::unknown(),
        },
        Value::Character(code) => characters(&[(i128::from(*code), i128::from(*code))]),
        Value::Symbol(_)
        | Value::Object {
            kind: ObjectKind::Symbol,
            ..
        } => atom(Leaf::Symbol),
        Value::Keyword(_)
        | Value::Object {
            kind: ObjectKind::Keyword,
            ..
        } => atom(Leaf::Keyword),
        Value::String(_)
        | Value::Opaque(_)
        | Value::Object {
            kind: ObjectKind::Other,
            ..
        } => return Bounds::unknown(),
    })
}

fn integer_bound(bound: IntegerBound) -> Bound {
    match bound {
        IntegerBound::Unbounded => None,
        IntegerBound::Inclusive(value) => Some((Num::Int(i128::from(value)), Openness::Closed)),
        IntegerBound::Exclusive(value) => Some((Num::Int(i128::from(value)), Openness::Open)),
    }
}

/// `None` when the endpoint has a representation this model cannot order.
pub fn real_bound(bound: &RealBound) -> Option<Bound> {
    let (value, openness) = match bound {
        RealBound::Unbounded => return Some(None),
        RealBound::Inclusive(value) => (value, Openness::Closed),
        RealBound::Exclusive(value) => (value, Openness::Open),
    };
    match value {
        Value::Integer(int) => Some(Some((Num::Int(i128::from(*int)), openness))),
        Value::Float(bits) => Some(Some((Num::Float(f64::from_bits(*bits)), openness))),
        Value::Ratio {
            numerator,
            denominator,
        } => Num::ratio(*numerator, *denominator).map(|num| Some((num, openness))),
        Value::Nil
        | Value::True
        | Value::Character(_)
        | Value::String(_)
        | Value::Symbol(_)
        | Value::Keyword(_)
        | Value::Object { .. }
        | Value::Opaque(_) => None,
    }
}
