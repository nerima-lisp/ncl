//! Type specifiers as sets of objects.
//!
//! `subtypep` and the array predicates share this model, so that they cannot
//! disagree. Every object belongs to exactly one component of a [`TypeSet`].

use std::collections::BTreeMap;

use crate::interval::{Bound, Domain, Intervals, Num, Openness};
use crate::{
    ArrayDimension, ArrayDimensions, IntegerBound, NamedType, NumberKind, RealBound, TypeSpecifier,
    Value,
};

/// Kinds of object that are not refined any further, except by identity.
#[derive(Clone, Copy)]
pub enum Leaf {
    Null,
    True,
    Keyword,
    Symbol,
    Package,
    CompiledFunction,
    Closure,
    HashTable,
    Stream,
    RandomState,
    Restart,
    Structure,
    #[expect(dead_code, reason = "reached only through the universal type")]
    Instance,
    Complex,
    #[expect(dead_code, reason = "reached only through the universal type")]
    Other,
}

const LEAVES: usize = 15;

/// Upgraded array element types. Types that are equivalent share one entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Element {
    T,
    Bit,
    Character,
    Fixnum,
    Signed,
    Unsigned,
    Float,
}

const ELEMENTS: [Element; 7] = [
    Element::T,
    Element::Bit,
    Element::Character,
    Element::Fixnum,
    Element::Signed,
    Element::Unsigned,
    Element::Float,
];

const FIXNUM_MAX: i128 = (1 << 62) - 1;
const FIXNUM_MIN: i128 = -(1 << 62);
const CHAR_MAX: i128 = 0x10_FFFF;

/// A finite set of values of one leaf kind, or the complement of one.
#[derive(Clone, Debug)]
struct Atoms {
    negated: bool,
    values: Vec<Value>,
}

impl Atoms {
    const fn none() -> Self {
        Self {
            negated: false,
            values: Vec::new(),
        }
    }

    const fn all() -> Self {
        Self {
            negated: true,
            values: Vec::new(),
        }
    }

    fn complement(&self) -> Self {
        Self {
            negated: !self.negated,
            values: self.values.clone(),
        }
    }

    fn intersect(&self, other: &Self) -> Self {
        let keep = |from: &[Value], to: &[Value], present: bool| -> Vec<Value> {
            from.iter()
                .filter(|value| to.contains(value) == present)
                .cloned()
                .collect()
        };
        let (negated, values) = match (self.negated, other.negated) {
            (false, false) => (false, keep(&self.values, &other.values, true)),
            (false, true) => (false, keep(&self.values, &other.values, false)),
            (true, false) => (false, keep(&other.values, &self.values, false)),
            (true, true) => {
                let mut values = self.values.clone();
                values.extend(keep(&other.values, &self.values, false));
                (true, values)
            }
        };
        Self { negated, values }
    }

    const fn is_empty(&self) -> bool {
        !self.negated && self.values.is_empty()
    }
}

/// A box of array dimensions: one interval set per axis.
type Dims = Vec<Intervals>;

fn axis_full() -> Intervals {
    Intervals::range(
        Domain::Discrete,
        Some((Num::Int(0), Openness::Closed)),
        None,
    )
}

fn box_intersect(a: &Dims, b: &Dims) -> Option<Dims> {
    let result: Dims = a.iter().zip(b).map(|(x, y)| x.intersect(y)).collect();
    (!result.iter().any(Intervals::is_empty)).then_some(result)
}

/// The parts of `piece` outside `hole`, as disjoint boxes.
fn box_subtract(piece: &Dims, hole: &Dims) -> Vec<Dims> {
    let mut rest = piece.clone();
    let mut result = Vec::new();
    for (axis, cut) in hole.iter().enumerate() {
        let Some(current) = rest.get(axis).cloned() else {
            break;
        };
        let mut outside = rest.clone();
        if let Some(slot) = outside.get_mut(axis) {
            *slot = current.intersect(&cut.complement());
        }
        if !outside.iter().any(Intervals::is_empty) {
            result.push(outside);
        }
        if let Some(slot) = rest.get_mut(axis) {
            *slot = current.intersect(cut);
        }
        if rest.iter().any(Intervals::is_empty) {
            break;
        }
    }
    result
}

/// A set of array shapes. Ranks absent from `ranks` are all in or all out.
#[derive(Clone, Debug)]
pub struct Shapes {
    default: bool,
    ranks: BTreeMap<usize, Vec<Dims>>,
}

impl Shapes {
    const fn none() -> Self {
        Self {
            default: false,
            ranks: BTreeMap::new(),
        }
    }

    const fn all() -> Self {
        Self {
            default: true,
            ranks: BTreeMap::new(),
        }
    }

    fn of_rank(rank: usize, dims: Dims) -> Self {
        Self {
            default: false,
            ranks: BTreeMap::from([(rank, vec![dims])]),
        }
    }

    fn boxes(&self, rank: usize) -> Vec<Dims> {
        self.ranks.get(&rank).cloned().unwrap_or_else(|| {
            if self.default {
                vec![vec![axis_full(); rank]]
            } else {
                Vec::new()
            }
        })
    }

    fn intersect(&self, other: &Self) -> Self {
        let ranks = self
            .ranks
            .keys()
            .chain(other.ranks.keys())
            .map(|&rank| {
                let theirs = other.boxes(rank);
                let boxes = self
                    .boxes(rank)
                    .iter()
                    .flat_map(|a| theirs.iter().filter_map(|b| box_intersect(a, b)))
                    .collect();
                (rank, boxes)
            })
            .collect();
        Self {
            default: self.default && other.default,
            ranks,
        }
    }

    fn complement(&self) -> Self {
        let ranks = self
            .ranks
            .iter()
            .map(|(&rank, holes)| {
                let mut pieces = vec![vec![axis_full(); rank]];
                for hole in holes {
                    pieces = pieces
                        .iter()
                        .flat_map(|piece| box_subtract(piece, hole))
                        .collect();
                }
                (rank, pieces)
            })
            .collect();
        Self {
            default: !self.default,
            ranks,
        }
    }

    fn is_empty(&self) -> bool {
        !self.default && self.ranks.values().all(Vec::is_empty)
    }

    /// Whether an array with these dimensions is in the set.
    pub fn contains(&self, dimensions: &[usize]) -> bool {
        let point: Dims = dimensions
            .iter()
            .map(|&length| {
                let length = i128::try_from(length).unwrap_or(i128::MAX);
                let end = Some((Num::Int(length), Openness::Closed));
                Intervals::range(Domain::Discrete, end, end)
            })
            .collect();
        self.boxes(dimensions.len())
            .iter()
            .any(|dims| box_intersect(dims, &point).is_some())
    }
}

/// A set of Lisp objects.
#[derive(Clone, Debug)]
pub struct TypeSet {
    atoms: [Atoms; LEAVES],
    integers: Intervals,
    ratios: Intervals,
    floats: Intervals,
    characters: Intervals,
    /// Indexed by element type, then by simplicity (non-simple first).
    arrays: [[Shapes; 2]; 7],
    /// A union of `car` by `cdr` rectangles.
    conses: Vec<(Component, Component)>,
}

/// One side of a cons rectangle; `None` is every object, which keeps the
/// representation of the universal type finite.
type Component = Option<Box<TypeSet>>;

impl TypeSet {
    pub fn empty() -> Self {
        Self {
            atoms: std::array::from_fn(|_| Atoms::none()),
            integers: Intervals::empty(Domain::Discrete),
            ratios: Intervals::empty(Domain::Ratio),
            floats: Intervals::empty(Domain::Dense),
            characters: Intervals::empty(Domain::Discrete),
            arrays: std::array::from_fn(|_| [Shapes::none(), Shapes::none()]),
            conses: Vec::new(),
        }
    }

    pub fn universe() -> Self {
        Self {
            atoms: std::array::from_fn(|_| Atoms::all()),
            integers: Intervals::full(Domain::Discrete),
            ratios: Intervals::full(Domain::Ratio),
            floats: Intervals::full(Domain::Dense),
            characters: character_range(0, CHAR_MAX),
            arrays: std::array::from_fn(|_| [Shapes::all(), Shapes::all()]),
            conses: vec![(None, None)],
        }
    }

    fn leaf(leaves: &[Leaf]) -> Self {
        let mut set = Self::empty();
        for &leaf in leaves {
            set.set_atoms(leaf, Atoms::all());
        }
        set
    }

    fn set_atoms(&mut self, leaf: Leaf, atoms: Atoms) {
        if let Some(slot) = self.atoms.iter_mut().nth(leaf_index(leaf)) {
            *slot = atoms;
        }
    }

    pub fn intersect(&self, other: &Self) -> Self {
        let mut result = Self::empty();
        for ((slot, a), b) in result.atoms.iter_mut().zip(&self.atoms).zip(&other.atoms) {
            *slot = a.intersect(b);
        }
        result.integers = self.integers.intersect(&other.integers);
        result.ratios = self.ratios.intersect(&other.ratios);
        result.floats = self.floats.intersect(&other.floats);
        result.characters = self.characters.intersect(&other.characters);
        for ((slot, a), b) in result
            .arrays
            .iter_mut()
            .flatten()
            .zip(self.arrays.iter().flatten())
            .zip(other.arrays.iter().flatten())
        {
            *slot = a.intersect(b);
        }
        for (car, cdr) in &self.conses {
            for (other_car, other_cdr) in &other.conses {
                push_rectangle(
                    &mut result.conses,
                    intersect_component(car, other_car),
                    intersect_component(cdr, other_cdr),
                );
            }
        }
        result
    }

    pub fn complement(&self) -> Self {
        let mut result = Self::empty();
        for (slot, atoms) in result.atoms.iter_mut().zip(&self.atoms) {
            *slot = atoms.complement();
        }
        result.integers = self.integers.complement();
        result.ratios = self.ratios.complement();
        result.floats = self.floats.complement();
        result.characters = character_range(0, CHAR_MAX).intersect(&self.characters.complement());
        for (slot, shapes) in result
            .arrays
            .iter_mut()
            .flatten()
            .zip(self.arrays.iter().flatten())
        {
            *slot = shapes.complement();
        }
        let mut rest: Vec<(Component, Component)> = vec![(None, None)];
        for (car, cdr) in &self.conses {
            let not_car = complement_component(car);
            let not_cdr = complement_component(cdr);
            let mut next = Vec::new();
            for (a, b) in &rest {
                push_rectangle(&mut next, intersect_component(a, &not_car), b.clone());
                push_rectangle(
                    &mut next,
                    intersect_component(a, car),
                    intersect_component(b, &not_cdr),
                );
            }
            rest = next;
        }
        result.conses = rest;
        result
    }

    pub fn union(&self, other: &Self) -> Self {
        self.complement()
            .intersect(&other.complement())
            .complement()
    }

    pub fn is_empty(&self) -> bool {
        self.atoms.iter().all(Atoms::is_empty)
            && self.integers.is_empty()
            && self.ratios.is_empty()
            && self.floats.is_empty()
            && self.characters.is_empty()
            && self.arrays.iter().flatten().all(Shapes::is_empty)
            && self.conses.is_empty()
    }

    pub fn is_subset(&self, other: &Self) -> bool {
        self.intersect(&other.complement()).is_empty()
    }

    /// The array shapes of one element type and simplicity.
    pub fn array_shapes(&self, element: Element, simple: bool) -> Shapes {
        ELEMENTS
            .iter()
            .zip(&self.arrays)
            .find(|(candidate, _)| **candidate == element)
            .map(|(_, pair)| {
                let [non_simple, simple_shapes] = pair;
                if simple {
                    simple_shapes.clone()
                } else {
                    non_simple.clone()
                }
            })
            .unwrap_or_else(Shapes::none)
    }

    fn arrays_of(elements: &[Element], simple_only: bool, shapes: &Shapes) -> Self {
        let mut set = Self::empty();
        for (element, [non_simple, simple]) in ELEMENTS.iter().zip(&mut set.arrays) {
            if elements.contains(element) {
                *simple = shapes.clone();
                if !simple_only {
                    *non_simple = shapes.clone();
                }
            }
        }
        set
    }

    fn cons(car: Component, cdr: Component) -> Self {
        let mut set = Self::empty();
        push_rectangle(&mut set.conses, car, cdr);
        set
    }
}

fn leaf_index(leaf: Leaf) -> usize {
    match leaf {
        Leaf::Null => 0,
        Leaf::True => 1,
        Leaf::Keyword => 2,
        Leaf::Symbol => 3,
        Leaf::Package => 4,
        Leaf::CompiledFunction => 5,
        Leaf::Closure => 6,
        Leaf::HashTable => 7,
        Leaf::Stream => 8,
        Leaf::RandomState => 9,
        Leaf::Restart => 10,
        Leaf::Structure => 11,
        Leaf::Instance => 12,
        Leaf::Complex => 13,
        Leaf::Other => 14,
    }
}

fn intersect_component(a: &Component, b: &Component) -> Component {
    match (a, b) {
        (None, other) | (other, None) => other.clone(),
        (Some(a), Some(b)) => Some(Box::new(a.intersect(b))),
    }
}

fn complement_component(component: &Component) -> Component {
    Some(Box::new(
        component
            .as_ref()
            .map_or_else(TypeSet::empty, |set| set.complement()),
    ))
}

fn push_rectangle(rectangles: &mut Vec<(Component, Component)>, car: Component, cdr: Component) {
    let empty = |component: &Component| component.as_ref().is_some_and(|set| set.is_empty());
    if !empty(&car) && !empty(&cdr) {
        rectangles.push((car, cdr));
    }
}

fn character_range(low: i128, high: i128) -> Intervals {
    Intervals::range(
        Domain::Discrete,
        Some((Num::Int(low), Openness::Closed)),
        Some((Num::Int(high), Openness::Closed)),
    )
}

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
    use Leaf::{Closure, CompiledFunction, Keyword, Null, Symbol, True};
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
        NamedType::Function => TypeSet::leaf(&[CompiledFunction, Closure]),
        NamedType::CompiledFunction => TypeSet::leaf(&[CompiledFunction]),
        NamedType::Cons => TypeSet::cons(None, None),
        NamedType::List => named_set(NamedType::Cons).union(&TypeSet::leaf(&[Null])),
        NamedType::Null => TypeSet::leaf(&[Null]),
        NamedType::Atom => named_set(NamedType::Cons).complement(),
        NamedType::Number => {
            reals(NumberKind::Real, None, None).union(&TypeSet::leaf(&[Leaf::Complex]))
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
        NamedType::Complex => TypeSet::leaf(&[Leaf::Complex]),
        NamedType::Character | NamedType::BaseChar => characters(&[(0, CHAR_MAX)]),
        NamedType::StandardChar => characters(&[(10, 10), (32, 126)]),
        NamedType::String | NamedType::BaseString => vectors(&[Element::Character], false),
        NamedType::SimpleString | NamedType::SimpleBaseString => {
            vectors(&[Element::Character], true)
        }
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
            _ => Bounds::unknown(),
        },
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

/// The element type an array declared with `spec` stores, or `None` when an
/// unexpanded name leaves it open. Mirrors `UPGRADED-ARRAY-ELEMENT-TYPE`.
pub fn upgraded_element(spec: &TypeSpecifier) -> Option<Element> {
    if matches!(spec, TypeSpecifier::Class(_)) {
        return Some(Element::T);
    }
    let Bounds { lower, upper } = bounds(spec);
    if !upper.is_subset(&lower) {
        return None;
    }
    if upper.is_empty() {
        return Some(Element::T);
    }
    let zero = Some((Num::Int(0), Openness::Closed));
    let one = Some((Num::Int(1), Openness::Closed));
    let fixnum = named_set(NamedType::Fixnum);
    let narrowest = [
        (Element::Bit, integers(zero, one)),
        (Element::Character, named_set(NamedType::Character)),
    ]
    .into_iter()
    .find(|(_, set)| upper.is_subset(set));
    Some(match narrowest {
        Some((element, _)) => element,
        None if upper.is_subset(&fixnum) && fixnum.is_subset(&upper) => Element::Fixnum,
        None if upper.is_subset(&integers(zero, None)) => Element::Unsigned,
        None if upper.is_subset(&named_set(NamedType::Integer)) => Element::Signed,
        None if upper.is_subset(&named_set(NamedType::Float)) => Element::Float,
        None => Element::T,
    })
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
        Value::Float(bits) => {
            let end = point(Num::Float(f64::from_bits(*bits)));
            let mut set = TypeSet::empty();
            set.floats = Intervals::range(Domain::Dense, end, end);
            set
        }
        Value::Character(code) => characters(&[(i128::from(*code), i128::from(*code))]),
        Value::Symbol(_) => atom(Leaf::Symbol),
        Value::Keyword(_) => atom(Leaf::Keyword),
        Value::String(_) | Value::Opaque(_) => return Bounds::unknown(),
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
        Value::Nil
        | Value::True
        | Value::Character(_)
        | Value::String(_)
        | Value::Symbol(_)
        | Value::Keyword(_)
        | Value::Opaque(_) => None,
    }
}

fn axis(dimension: ArrayDimension) -> Intervals {
    let length = |value: usize| Num::Int(i128::try_from(value).unwrap_or(i128::MAX));
    match dimension {
        ArrayDimension::Any => axis_full(),
        ArrayDimension::Exact(value) => {
            let end = Some((length(value), Openness::Closed));
            Intervals::range(Domain::Discrete, end, end)
        }
        ArrayDimension::Exclusive(value) => axis_full().intersect(&Intervals::range(
            Domain::Discrete,
            None,
            Some((length(value), Openness::Open)),
        )),
    }
}

/// The shapes named by the dimension part of an array specifier.
pub fn shapes(dimensions: Option<&ArrayDimensions>) -> Shapes {
    match dimensions {
        None | Some(ArrayDimensions::Wild) => Shapes::all(),
        Some(ArrayDimensions::Rank(rank)) => Shapes::of_rank(*rank, vec![axis_full(); *rank]),
        Some(ArrayDimensions::Ranks(dimensions)) => Shapes::of_rank(
            dimensions.len(),
            dimensions.iter().copied().map(axis).collect(),
        ),
    }
}
