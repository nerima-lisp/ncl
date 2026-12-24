//! Dependency-free intermediate representation shared by the compiler lanes.

mod builder;
mod fixnum;
mod text;
mod types;
mod verify;

pub use builder::FunctionBuilder;
pub use fixnum::*;
pub use text::{ParseError, parse};
pub use types::*;
pub use verify::{
    AddressLivenessBoundary, Dominators, VerifyError, proven_fixnum_values, successors, verify,
};

#[cfg(test)]
mod tests;
