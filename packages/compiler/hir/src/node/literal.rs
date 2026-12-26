use crate::ids::SymbolId;

/// A chain of conses: its elements in order and the atom that ends it.
///
/// [`Literal::list`] is the only constructor, so there is at least one element
/// and the tail is never a list.
#[derive(Clone, Debug, Eq, PartialEq)]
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

/// A literal datum represented without runtime heap pointers.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Literal {
    /// The empty list.
    Nil,
    /// The canonical true symbol.
    True,
    /// A symbol reference.
    Symbol(SymbolId),
    /// A package resolved through its name.
    Package(String),
    /// A global function resolved through its interned name.
    GlobalFunction(SymbolId),
    /// A numeric datum.
    Number(NumberLiteral),
    /// A Unicode scalar value stored as its code point.
    Character(u32),
    /// A string as Unicode scalar values.
    String(Vec<char>),
    /// A pathname namestring as Unicode scalar values.
    Pathname(Vec<char>),
    /// One or more cons cells.
    List(ListLiteral),
    /// A vector datum.
    Vector(Vec<Self>),
    /// A general array datum in row-major order.
    Array {
        /// The identity used to preserve sharing of this source literal object.
        identity: u32,
        /// The extent of each axis, as returned by ARRAY-DIMENSIONS.
        dimensions: Vec<usize>,
        /// The array's storage element representation.
        element_type: LiteralElementType,
        /// Row-major elements.
        elements: Vec<Self>,
    },
    /// A rank-one specialized simple array; its element count is its length.
    SpecializedArray {
        /// The identity used to preserve sharing of this source literal object.
        identity: u32,
        /// The array's storage element representation.
        element_type: LiteralElementType,
        /// Row-major elements.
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
}

/// Numeric literal forms supported by the front-end datum model.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NumberLiteral {
    /// A fixnum.
    Fixnum(i64),
    /// A bignum in little-endian 32-bit limbs.
    Bignum {
        /// Whether the integer is negative.
        negative: bool,
        /// Little-endian 32-bit limbs.
        limbs: Vec<u32>,
    },
    /// A ratio of numeric values.
    Ratio {
        /// The numerator.
        numerator: Box<Self>,
        /// The denominator.
        denominator: Box<Self>,
    },
    /// A single-precision float's IEEE 754 bit pattern.
    SingleFloat(u32),
    /// A double-precision float's IEEE 754 bit pattern.
    DoubleFloat(u64),
    /// A complex number.
    Complex {
        /// The real part.
        real: Box<Self>,
        /// The imaginary part.
        imaginary: Box<Self>,
    },
}

/// Storage representation for literal array elements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LiteralElementType {
    /// General Lisp objects.
    T,
    /// One-bit values.
    Bit,
    /// Characters.
    Character,
    /// Base characters.
    BaseChar,
    /// Fixnums.
    Fixnum,
    /// Signed integers.
    Signed,
    /// Unsigned integers.
    Unsigned,
    /// Single-precision floats.
    SingleFloat,
    /// Double-precision floats.
    DoubleFloat,
    /// No values: the empty type.
    Nil,
}
