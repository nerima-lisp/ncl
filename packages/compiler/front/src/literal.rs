//! Readable data that the AST can carry without holding a heap value.
//!
//! `Literal` mirrors the object model's readable surface structurally, so
//! `quote`d data and self-evaluating atoms survive independently of the heap.
//! It is the AST counterpart of `ncl_ir::Constant` plus the structural data
//! that `Constant::Object` defers to the constant table.

use ncl_object::ArrayElementType;

use crate::symbols::SymbolRef;

/// A numeric literal.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum NumberLiteral {
    /// An integer that fits the fixnum range.
    Fixnum(i64),
    /// An integer wider than a fixnum, as little-endian 32-bit limbs.
    Bignum {
        /// Whether the value is negative.
        negative: bool,
        /// Little-endian limbs, least significant first.
        limbs: Vec<u32>,
    },
    /// A ratio of two integers.
    Ratio {
        /// The numerator.
        numerator: Box<Self>,
        /// The denominator.
        denominator: Box<Self>,
    },
    /// A single-precision float.
    SingleFloat(f32),
    /// A double-precision float.
    DoubleFloat(f64),
    /// A complex number.
    Complex {
        /// The real part.
        real: Box<Self>,
        /// The imaginary part.
        imaginary: Box<Self>,
    },
}

/// A chain of conses: its elements in order and the atom that ends it.
///
/// [`Literal::list`] is the only constructor, so there is at least one element
/// and the tail is never a list.
#[derive(Clone, Debug, PartialEq)]
pub struct ListLiteral {
    elements: Vec<Literal>,
    tail: Box<Literal>,
}

impl ListLiteral {
    /// The elements, in order.
    #[must_use]
    pub fn elements(&self) -> &[Literal] {
        &self.elements
    }

    /// The last cdr: `nil` for a proper list.
    #[must_use]
    pub const fn tail(&self) -> &Literal {
        &self.tail
    }

    /// The elements in order, then the last cdr.
    pub fn parts(&self) -> impl Iterator<Item = &Literal> {
        self.elements.iter().chain(std::iter::once(&*self.tail))
    }
}

/// A datum that the AST can represent without holding a heap value.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Literal {
    /// The empty list, `nil`.
    Nil,
    /// The canonical true value, `t`.
    T,
    /// A symbol.
    Symbol(SymbolRef),
    /// A package resolved through its name.
    Package(String),
    /// A global function resolved through its interned name.
    GlobalFunction(SymbolRef),
    /// A number.
    Number(NumberLiteral),
    /// A character, as a Unicode scalar value.
    Character(u32),
    /// A string, as Unicode scalar values.
    String(Vec<char>),
    /// A string with its source identity, so every reference stays `eq`.
    SharedString {
        /// The source object's identity within this expansion.
        identity: u32,
        /// The string, as Unicode scalar values.
        characters: Vec<char>,
    },
    /// A pathname namestring.
    Pathname(Vec<char>),
    /// A pathname with its source identity for shared quoted objects.
    SharedPathname {
        /// The source object's identity within this expansion.
        identity: u32,
        /// The pathname namestring.
        namestring: Vec<char>,
    },
    /// A live object that no structural literal reproduces, such as a general
    /// array or a structure. The expander holds the object under `identity`,
    /// and the compiled code refers to that object itself.
    Object {
        /// The object's identity within this expansion.
        identity: u32,
    },
    /// One or more cons cells.
    List(ListLiteral),
    /// A simple vector.
    Vector(Vec<Self>),
    /// A general array, in row-major order.
    Array {
        /// The source object's identity within this expansion.
        identity: u32,
        /// Its dimensions, most significant first.
        dimensions: Vec<usize>,
        /// Its element representation in the object layer.
        element_type: ArrayElementType,
        /// The row-major elements.
        elements: Vec<Self>,
    },
    /// A specialized simple array with its storage element type.
    SpecializedArray {
        /// The source object's identity within this expansion.
        identity: u32,
        /// Its element representation in the object layer.
        element_type: ArrayElementType,
        /// Its row-major elements.
        elements: Vec<Self>,
    },
}

impl Literal {
    /// Build the list of `elements` that ends in `tail`.
    ///
    /// A list as `tail` continues the same chain, and no elements yield `tail`.
    #[must_use]
    pub fn list(mut elements: Vec<Self>, tail: Self) -> Self {
        let tail = match tail {
            Self::List(rest) => {
                elements.extend(rest.elements);
                rest.tail
            }
            atom => Box::new(atom),
        };
        if elements.is_empty() {
            return *tail;
        }
        Self::List(ListLiteral { elements, tail })
    }

    /// Build a fixnum literal.
    #[must_use]
    pub const fn fixnum(value: i64) -> Self {
        Self::Number(NumberLiteral::Fixnum(value))
    }

    /// Build a double-float literal.
    #[must_use]
    pub const fn double(value: f64) -> Self {
        Self::Number(NumberLiteral::DoubleFloat(value))
    }

    /// Whether this datum evaluates to itself when it appears as a form.
    #[must_use]
    pub const fn is_self_evaluating(&self) -> bool {
        !matches!(self, Self::Symbol(_) | Self::List(_))
    }

    /// Collect a proper list of data into a vector.
    ///
    /// Returns `None` for a dotted list; callers turn that into
    /// [`FrontError::ImproperList`](crate::FrontError::ImproperList).
    #[must_use]
    pub fn list_elements(&self) -> Option<Vec<&Self>> {
        if matches!(self, Self::Nil) {
            return Some(Vec::new());
        }
        let Self::List(list) = self else {
            return None;
        };
        matches!(*list.tail, Self::Nil).then(|| list.elements.iter().collect())
    }
}
