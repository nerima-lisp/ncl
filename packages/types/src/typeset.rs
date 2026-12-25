//! Type specifiers as sets of objects.
//!
//! `subtypep` and the array predicates share this model, so that they cannot
//! disagree. Every object belongs to exactly one component of a [`TypeSet`].

mod shapes;
mod specifier;

pub use shapes::Shapes;
pub use specifier::{bounds, upgraded_element};

use crate::Value;
use crate::interval::{Domain, Intervals, Num, Openness};
use ncl_object::ArrayElementType;

/// Kinds of object that are not refined any further, except by identity.
#[derive(Clone, Copy)]
pub enum Leaf {
    Null,
    True,
    Keyword,
    Symbol,
    Package,
    Function,
    HashTable,
    Stream,
    RandomState,
    Restart,
    Structure,
    #[expect(dead_code, reason = "reached only through the universal type")]
    Instance,
    ComplexRational,
    ComplexFloat,
    /// `-0.0`, which `eql` tells apart from the `0.0` on the float line.
    NegativeZero,
    #[expect(dead_code, reason = "reached only through the universal type")]
    Other,
}

const LEAVES: usize = 16;

/// Upgraded array element types. Types that are equivalent share one entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Element {
    /// Any object.
    T,
    /// No object.
    Nil,
    /// `bit`.
    Bit,
    /// `character`.
    Character,
    /// `fixnum`, whose arrays belong to the types of [`Element::Signed`] arrays.
    Fixnum,
    /// Signed integers.
    Signed,
    /// Unsigned integers.
    Unsigned,
    /// Floating point numbers.
    Float,
}

impl Element {
    /// The array representation that `make-array` chooses for this element type.
    #[must_use]
    pub const fn array_element_type(self) -> ArrayElementType {
        match self {
            Self::T => ArrayElementType::T,
            Self::Nil => ArrayElementType::Nil,
            Self::Bit => ArrayElementType::Bit,
            Self::Character => ArrayElementType::Character,
            Self::Fixnum | Self::Signed => ArrayElementType::Signed,
            Self::Unsigned => ArrayElementType::Unsigned,
            Self::Float => ArrayElementType::SingleFloat,
        }
    }
}

/// The element types that specifiers upgrade to.
const ELEMENTS: [Element; 7] = [
    Element::T,
    Element::Nil,
    Element::Bit,
    Element::Character,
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
        if let Some(slot) = self.atoms.get_mut(leaf_index(leaf)) {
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

    /// Whether the set holds any object of this leaf kind.
    pub fn holds(&self, leaf: Leaf) -> bool {
        self.atoms
            .get(leaf_index(leaf))
            .is_some_and(|atoms| !atoms.is_empty())
    }

    pub fn is_subset(&self, other: &Self) -> bool {
        self.intersect(&other.complement()).is_empty()
    }

    /// The array shapes of one element type and simplicity.
    pub fn array_shapes(&self, element: Element, simple: bool) -> Shapes {
        let element = if element == Element::Fixnum {
            Element::Signed
        } else {
            element
        };
        ELEMENTS
            .iter()
            .zip(&self.arrays)
            .find(|(candidate, _)| **candidate == element)
            .map_or_else(Shapes::none, |(_, pair)| {
                let [non_simple, simple_shapes] = pair;
                if simple {
                    simple_shapes.clone()
                } else {
                    non_simple.clone()
                }
            })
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
        Leaf::Function => 5,
        Leaf::HashTable => 7,
        Leaf::Stream => 8,
        Leaf::RandomState => 9,
        Leaf::Restart => 10,
        Leaf::Structure => 11,
        Leaf::Instance => 12,
        Leaf::ComplexRational => 13,
        Leaf::ComplexFloat => 14,
        Leaf::Other => 15,
        Leaf::NegativeZero => 6,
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
