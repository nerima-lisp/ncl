//! Type specifiers, predicates, and type errors.
//!
//! This crate parses Common Lisp type specifiers into [`TypeSpecifier`] value
//! objects and answers [`typep()`] and [`subtypep()`] queries over them. It also
//! registers the standard type names, class names, and type-related functions
//! it owns ([`register()`]) into a [`ncl_object::Runtime`].

mod adapter;
pub mod builtins;
pub mod declaration_names;
mod deftype;
mod domain;
pub mod error;
mod instance_type;
mod interval;
pub mod lambda_body;
pub mod parse;
pub mod register;
pub mod subtypep;
pub(crate) mod text;
pub mod type_specifier;
pub mod typep;
mod typeset;

pub use deftype::{DeftypeExpanderCaller, expand_deftype_specifier, expand_deftype_specifier_with};
pub use error::TypeError;
pub use parse::{parse_type_specifier, parse_type_specifier_with_runtime};
pub use register::register;
pub use subtypep::subtypep;
pub use type_specifier::{
    ArrayDimension, ArrayDimensions, IntegerBound, NamedType, NumberKind, ObjectKind, RealBound,
    TypeSpecifier, Value,
};
pub use typep::typep;
pub use typeset::{Element, upgraded_element};

/// Serialize a type-specifier value at the object-layer boundary.
pub use adapter::{ObjectRoot, serialize_value};
